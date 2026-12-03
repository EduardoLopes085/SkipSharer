use std::{path::PathBuf, sync::Mutex};

use serde::Serialize;
use skipsharer_server::TlsIdentity;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

use super::{Desktop, SERVER_UNAVAILABLE, selected_path};

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum HttpsStatus {
    Disabled,
    Configured,
    Invalid,
}

pub(super) struct HttpsProfile {
    path: PathBuf,
    identity: Mutex<Result<Option<TlsIdentity>, String>>,
}

impl HttpsProfile {
    pub(super) fn load(path: PathBuf) -> Self {
        let identity = TlsIdentity::load(&path).map_err(|_| {
            "A configuração HTTPS está ilegível. Importe o certificado e a chave novamente."
                .to_owned()
        });
        Self {
            path,
            identity: Mutex::new(identity),
        }
    }

    pub(super) fn identity(&self) -> Result<Option<TlsIdentity>, String> {
        self.identity
            .lock()
            .map_err(|_| SERVER_UNAVAILABLE.to_owned())?
            .clone()
    }

    pub(super) fn status(&self) -> HttpsStatus {
        match self.identity() {
            Ok(None) => HttpsStatus::Disabled,
            Ok(Some(_)) => HttpsStatus::Configured,
            Err(_) => HttpsStatus::Invalid,
        }
    }
}

#[tauri::command]
pub(super) async fn import_https(app: AppHandle) -> Result<bool, String> {
    let desktop = app.state::<Desktop>();
    ensure_stopped(&desktop)?;
    let Some(chain) = pick(
        &app,
        "Selecione a cadeia de certificados PEM",
        &["pem", "crt", "cer"],
    )
    .await?
    else {
        return Ok(false);
    };
    let Some(key) = pick(
        &app,
        "Selecione a chave privada PEM sem senha",
        &["pem", "key"],
    )
    .await?
    else {
        return Ok(false);
    };
    let _lifecycle = desktop
        .lifecycle
        .acquire()
        .await
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())?;
    ensure_stopped(&desktop)?;
    let profile = &desktop.local()?.https;
    let path = profile.path.clone();
    let identity = tauri::async_runtime::spawn_blocking(move || TlsIdentity::import(&chain, &key, &path))
        .await.map_err(|_| SERVER_UNAVAILABLE.to_owned())?
        .map_err(|_| "Não foi possível importar o HTTPS. Confira a cadeia PEM, a chave correspondente sem senha e as permissões dos arquivos.".to_owned())?;
    *profile
        .identity
        .lock()
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())? = Ok(Some(identity));
    Ok(true)
}

#[tauri::command]
pub(super) async fn disable_https(app: AppHandle) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let _lifecycle = desktop
        .lifecycle
        .acquire()
        .await
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())?;
    ensure_stopped(&desktop)?;
    let profile = &desktop.local()?.https;
    let path = profile.path.clone();
    tauri::async_runtime::spawn_blocking(move || TlsIdentity::remove(&path))
        .await
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())?
        .map_err(|_| "Não foi possível remover a configuração HTTPS.".to_owned())?;
    *profile
        .identity
        .lock()
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())? = Ok(None);
    Ok(())
}

fn ensure_stopped(desktop: &Desktop) -> Result<(), String> {
    let local = desktop.local()?;
    if desktop.server()?.is_some() || local.network.is_automatic() {
        return Err("Pare o servidor LAN antes de alterar o HTTPS.".to_owned());
    }
    Ok(())
}

async fn pick(app: &AppHandle, title: &str, extensions: &[&str]) -> Result<Option<String>, String> {
    let (send, receive) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .add_filter("Arquivos PEM", extensions)
        .pick_file(move |file| {
            drop(send.send(file));
        });
    receive
        .await
        .map_err(|_| "Não foi possível abrir o seletor de arquivos.".to_owned())?
        .map(selected_path)
        .transpose()
        .map_err(str::to_owned)
}
