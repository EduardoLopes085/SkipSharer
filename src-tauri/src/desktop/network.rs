use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use serde::Serialize;
use skipsharer_server::{LanServer, NetworkConfig, TlsIdentity};
use tauri::{AppHandle, Manager};
use tokio::{net::TcpStream, sync::Notify, time::timeout};

use super::{Desktop, WINDOW, report};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum ListenerStatus {
    Stopped,
    Reconnecting,
    ReachableFromPc,
    UnreachableFromPc,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum CertificateStatus {
    Http,
    Invalid,
    NoAddress,
    Matches,
    DoesNotMatch,
}

#[derive(Serialize)]
pub(super) struct NetworkDiagnosis {
    listener: ListenerStatus,
    origin: Option<String>,
    configured_port: u16,
    active_port: Option<u16>,
    certificate: CertificateStatus,
    checked_ip: Option<IpAddr>,
    suggested_ip: Option<IpAddr>,
}

#[tauri::command]
pub(super) async fn diagnose_connection(app: AppHandle) -> Result<NetworkDiagnosis, String> {
    let desktop = app.state::<Desktop>();
    let local = desktop.local()?;
    let config = local.network.config()?;
    let tls = local.https.identity();
    let automatic = local.network.is_automatic();
    let server = desktop
        .server()?
        .as_ref()
        .filter(|server| server.is_running())
        .map(|server| (server.address(), server.origin()));
    let suggested_ip = suggest().await.ok().flatten();
    let checked_ip = server
        .as_ref()
        .map(|(address, _)| address.ip())
        .or(config.ip)
        .or(suggested_ip);
    let listener = match &server {
        Some((address, _)) if probe(*address).await => ListenerStatus::ReachableFromPc,
        Some(_) => ListenerStatus::UnreachableFromPc,
        None if automatic => ListenerStatus::Reconnecting,
        None => ListenerStatus::Stopped,
    };
    Ok(NetworkDiagnosis {
        listener,
        configured_port: config.port.get(),
        active_port: server.as_ref().map(|(address, _)| address.port()),
        origin: server.map(|(_, origin)| origin),
        certificate: certificate_status(tls.as_ref().map(Option::as_ref), checked_ip),
        checked_ip,
        suggested_ip,
    })
}

async fn probe(address: SocketAddr) -> bool {
    timeout(Duration::from_secs(2), TcpStream::connect(address))
        .await
        .is_ok_and(|result| result.is_ok())
}

fn certificate_status(
    tls: Result<Option<&TlsIdentity>, &String>,
    ip: Option<IpAddr>,
) -> CertificateStatus {
    match (tls, ip) {
        (Err(_), _) => CertificateStatus::Invalid,
        (Ok(None), _) => CertificateStatus::Http,
        (Ok(Some(_)), None) => CertificateStatus::NoAddress,
        (Ok(Some(tls)), Some(ip)) if tls.accepts_ip(ip) => CertificateStatus::Matches,
        (Ok(Some(_)), Some(_)) => CertificateStatus::DoesNotMatch,
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reachability_check_can_distinguish_a_listener_from_a_closed_port()
    -> std::io::Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let address = listener.local_addr()?;
        assert!(probe(address).await);
        drop(listener);
        assert!(!probe(address).await);
        Ok(())
    }
}
