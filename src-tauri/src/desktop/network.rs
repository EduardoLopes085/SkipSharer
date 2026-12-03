use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use skipsharer_server::{LanServer, NetworkConfig};
use tauri::{AppHandle, Manager};
use tokio::sync::Notify;

use super::{Desktop, WINDOW, report};

pub(super) struct NetworkState {
    path: PathBuf,
    config: Mutex<NetworkConfig>,
    automatic: AtomicBool,
    changed: Notify,
}

impl NetworkState {
    pub(super) fn load(path: PathBuf) -> Self {
        let config = NetworkConfig::load(&path).unwrap_or_default();
        Self {
            path,
            config: Mutex::new(config),
            automatic: AtomicBool::new(false),
            changed: Notify::new(),
        }
    }

    pub(super) fn config(&self) -> Result<NetworkConfig, String> {
        self.config
            .lock()
            .map(|config| *config)
            .map_err(|_| "As preferências de rede estão indisponíveis.".to_owned())
    }

    pub(super) async fn save(&self, config: NetworkConfig) -> Result<(), String> {
        if self.config()? == config {
            return Ok(());
        }
        let path = self.path.clone();
        let error = "Não foi possível salvar as preferências de rede.";
        tauri::async_runtime::spawn_blocking(move || config.save(&path))
            .await
            .map_err(|_| error.to_owned())?
            .map_err(|_| error.to_owned())?;
        *self.config.lock().map_err(|_| error.to_owned())? = config;
        Ok(())
    }

    pub(super) fn is_automatic(&self) -> bool {
        self.automatic.load(Ordering::Acquire)
    }

    pub(super) fn set_automatic(&self, enabled: bool) {
        if self.automatic.swap(enabled, Ordering::AcqRel) != enabled {
            self.changed.notify_one();
        }
    }
}

pub(super) async fn suggest() -> Result<Option<IpAddr>, String> {
    let error = "Não foi possível detectar o endereço de rede.";
    tauri::async_runtime::spawn_blocking(skipsharer_windows_network::suggest_ipv4)
        .await
        .map_err(|_| error.to_owned())?
        .map(|ip| ip.map(IpAddr::from))
        .map_err(|_| error.to_owned())
}

pub(super) async fn monitor(app: AppHandle) {
    let desktop = app.state::<Desktop>();
    let Ok(local) = desktop.local() else { return };
    loop {
        if !local.network.is_automatic() {
            local.network.changed.notified().await;
            continue;
        }
        let changed = reconcile(&desktop).await;
        if changed && let Some(window) = app.get_webview_window(WINDOW) {
            report(window.eval("window.dispatchEvent(new Event('skipsharer-refresh'))"));
        }
        tokio::select! {
            () = local.network.changed.notified() => {}
            () = tokio::time::sleep(Duration::from_secs(5)) => {}
        }
    }
}

async fn reconcile(desktop: &Desktop) -> bool {
    let Ok(_lifecycle) = desktop.lifecycle.acquire().await else {
        return false;
    };
    let Ok(local) = desktop.local() else {
        return false;
    };
    if !local.network.is_automatic() {
        return false;
    }
    let (Ok(config), Ok(suggested), Ok(tls)) = (
        local.network.config(),
        suggest().await,
        local.https.identity(),
    ) else {
        return false;
    };
    let current = desktop.server().ok().and_then(|server| {
        server
            .as_ref()
            .filter(|server| server.is_running())
            .map(LanServer::address)
    });
    if current.map(|address| address.ip()) == suggested {
        return false;
    }
    // Stopping first clears invites and leaves at most one live listen address.
    report(desktop.stop_listener().await);
    if let Some(ip) = suggested {
        let started = LanServer::start_with_transport(
            local.library.clone(),
            local.devices.clone(),
            SocketAddr::new(ip, config.port.get()),
            tls,
        )
        .await;
        if let Ok(listener) = started
            && let Ok(mut server) = desktop.server()
        {
            *server = Some(listener);
            return true;
        }
    }
    current.is_some()
}
