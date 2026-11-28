use std::{
    fs::{self, File, OpenOptions},
    net::{IpAddr, SocketAddr},
    sync::{Mutex, MutexGuard, OnceLock},
};

use serde::Serialize;
use skipsharer_server::{Devices, LanServer, Library, LocalItem, PairingInvite, SecretInvite};
use tauri::{
    AppHandle, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tokio::sync::{Semaphore, oneshot};
use uuid::Uuid;

const WINDOW: &str = "main";
const SERVER_UNAVAILABLE: &str = "O controle de compartilhamento está indisponível.";

struct Desktop {
    data: OnceLock<Result<LocalState, String>>,
    server: Mutex<Option<LanServer>>,
    lifecycle: Semaphore,
}

struct LocalState {
    library: Library,
    devices: Devices,
    lock: Mutex<Option<File>>,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            data: OnceLock::new(),
            server: Mutex::new(None),
            lifecycle: Semaphore::new(1),
        }
    }
}

impl Desktop {
    fn local(&self) -> Result<&LocalState, String> {
        self.data
            .get()
            .ok_or_else(|| "A biblioteca ainda está carregando.".to_owned())?
            .as_ref()
            .map_err(Clone::clone)
    }

    fn server(&self) -> Result<MutexGuard<'_, Option<LanServer>>, String> {
        self.server
            .lock()
            .map_err(|_| SERVER_UNAVAILABLE.to_owned())
    }

    async fn stop(&self) -> Result<(), String> {
        let _lifecycle = self
            .lifecycle
            .acquire()
            .await
            .map_err(|_| SERVER_UNAVAILABLE.to_owned())?;
        let server = self.server()?.take();
        if let Some(server) = server {
            server.stop().await.map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Snapshot {
    ready: bool,
    items: Vec<LocalItem>,
    address: Option<String>,
    secret: Option<SecretInvite>,
}

#[derive(Serialize)]
struct Selection {
    selected: usize,
    errors: Vec<String>,
}

#[tauri::command]
fn snapshot(desktop: State<'_, Desktop>) -> Result<Snapshot, String> {
    if desktop.data.get().is_none() {
        return Ok(Snapshot {
            ready: false,
            items: Vec::new(),
            address: None,
            secret: None,
        });
    }
    let local = desktop.local()?;
    let server = desktop.server()?;
    let running = server.as_ref().filter(|server| server.is_running());
    Ok(Snapshot {
        ready: true,
        items: local
            .library
            .list_local()
            .map_err(|error| error.to_string())?,
        address: running.map(|server| server.address().to_string()),
        secret: running
            .map(LanServer::secret_invite)
            .transpose()
            .map_err(|error| error.to_string())?
            .flatten(),
    })
}

#[tauri::command]
async fn suggest_lan_ip() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(skipsharer_windows_network::suggest_ipv4)
        .await
        .map_err(|_| "Não foi possível detectar o endereço de rede.".to_owned())?
        .map(|ip| ip.map(|address| address.to_string()))
        .map_err(|_| "Não foi possível detectar o endereço de rede.".to_owned())
}

#[tauri::command]
async fn choose_files(app: AppHandle) -> Result<Selection, String> {
    let desktop = app.state::<Desktop>();
    let library = &desktop.local()?.library;
    let (send, receive) = oneshot::channel();
    app.dialog().file().pick_files(move |files| {
        drop(send.send(files));
    });
    let files = receive
        .await
        .map_err(|_| "Não foi possível abrir o seletor de arquivos.")?
        .unwrap_or_default();
    let mut result = Selection {
        selected: files.len(),
        errors: Vec::new(),
    };
    let paths = files
        .into_iter()
        .filter_map(|file| match selected_path(file) {
            Ok(path) => Some(path),
            Err(error) => {
                result.errors.push(error.to_owned());
                None
            }
        })
        .collect();
    for added in library.add_files(paths).await {
        if let Err(error) = added {
            result.errors.push(error.to_string());
        }
    }
    Ok(result)
}

fn selected_path(file: FilePath) -> Result<String, &'static str> {
    file.into_path()
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
        .ok_or("O caminho do arquivo não é compatível.")
}

#[tauri::command]
async fn choose_secret(app: AppHandle) -> Result<(), String> {
    let (send, receive) = oneshot::channel();
    app.dialog().file().pick_file(move |file| {
        drop(send.send(file));
    });
    let Some(file) = receive
        .await
        .map_err(|_| "Não foi possível abrir o seletor de arquivos.")?
    else {
        return Ok(());
    };
    let desktop = app.state::<Desktop>();
    let _lifecycle = desktop
        .lifecycle
        .acquire()
        .await
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())?;
    if !desktop
        .server()?
        .as_ref()
        .is_some_and(LanServer::is_running)
    {
        return Err("Inicie o servidor LAN primeiro.".to_owned());
    }
    desktop
        .local()?
        .library
        .create_secret(selected_path(file)?)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn cancel_secret(desktop: State<'_, Desktop>) -> Result<(), String> {
    desktop
        .server()?
        .as_ref()
        .ok_or("O servidor LAN está parado.")?
        .cancel_secret()
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn remove_file(app: AppHandle, id: String) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let id = Uuid::parse_str(&id).map_err(|_| "Identificador de arquivo inválido.")?;
    desktop
        .local()?
        .library
        .remove(id)
        .await
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
async fn set_shared(app: AppHandle, id: String, shared: bool) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let id = Uuid::parse_str(&id).map_err(|_| "Identificador de arquivo inválido.")?;
    if !desktop
        .local()?
        .library
        .set_shared(id, shared)
        .await
        .map_err(|error| error.to_string())?
    {
        return Err("Arquivo indisponível na biblioteca.".to_owned());
    }
    Ok(())
}

#[tauri::command]
async fn start_server(app: AppHandle, ip: String, port: u16) -> Result<(), String> {
    let desktop = app.state::<Desktop>();
    let ip = ip
        .trim()
        .parse::<IpAddr>()
        .map_err(|_| "Informe o endereço IP privado deste PC.")?;
    if port == 0 {
        return Err("Informe uma porta entre 1 e 65535.".to_owned());
    }
    let _lifecycle = desktop
        .lifecycle
        .acquire()
        .await
        .map_err(|_| SERVER_UNAVAILABLE.to_owned())?;
    if desktop
        .server()?
        .as_ref()
        .is_some_and(LanServer::is_running)
    {
        return Err("Pare o servidor LAN antes de trocar o endereço.".to_owned());
    }
    let local = desktop.local()?;
    let server = LanServer::start_with_devices(
        local.library.clone(),
        local.devices.clone(),
        SocketAddr::new(ip, port),
    )
    .await
    .map_err(|error| error.to_string())?;
    *desktop.server()? = Some(server);
    Ok(())
}

#[tauri::command]
async fn stop_server(app: AppHandle) -> Result<(), String> {
    app.state::<Desktop>().stop().await
}

#[tauri::command]
fn pairing_invite(desktop: State<'_, Desktop>) -> Result<PairingInvite, String> {
    desktop
        .server()?
        .as_ref()
        .ok_or("Inicie o compartilhamento primeiro.")?
        .pairing_invite()
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn current_pairing(desktop: State<'_, Desktop>) -> Result<Option<PairingInvite>, String> {
    desktop
        .server()?
        .as_ref()
        .filter(|server| server.is_running())
        .map(LanServer::current_pairing)
        .transpose()
        .map(Option::flatten)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn close_pairing(desktop: State<'_, Desktop>) -> Result<(), String> {
    if let Some(server) = desktop.server()?.as_ref() {
        server.close_pairing().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn revoke_devices(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Desktop>()
            .server()?
            .as_ref()
            .ok_or("O compartilhamento está pausado.")?
            .revoke_devices()
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|_| SERVER_UNAVAILABLE.to_owned())?
}

fn load_local_state(app: AppHandle) {
    tauri::async_runtime::spawn_blocking(move || {
        let loaded = (|| {
            let directory = app
                .path()
                .app_local_data_dir()
                .map_err(|_| "Não foi possível localizar os dados do SkipSharer.".to_owned())?;
            fs::create_dir_all(&directory)
                .map_err(|_| "Não foi possível preparar os dados do SkipSharer.".to_owned())?;
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(directory.join("state.lock"))
                .map_err(|_| "Não foi possível abrir os dados do SkipSharer.".to_owned())?;
            lock.try_lock().map_err(|_| {
                "Outra instância do SkipSharer está usando os dados deste perfil.".to_owned()
            })?;
            let library =
                Library::load(directory.join("history.json")).map_err(|error| error.to_string())?;
            let devices = Devices::load(directory.join("devices.dat")).map_err(|_| {
                "Não foi possível ler os pareamentos salvos neste perfil do Windows.".to_owned()
            })?;
            Ok(LocalState {
                library,
                devices,
                lock: Mutex::new(Some(lock)),
            })
        })();
        let _ = app.state::<Desktop>().data.set(loaded);
        if let Some(window) = app.get_webview_window(WINDOW) {
            report(window.eval("window.dispatchEvent(new Event('skipsharer-refresh'))"));
        }
    });
}

fn show_window(app: &AppHandle, settings: bool) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window(WINDOW) {
        if settings {
            window.eval("window.location.hash = 'configuracoes'")?;
        }
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    let window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("index.html".into()))
        .title("SkipSharer")
        .inner_size(1060.0, 720.0)
        .min_inner_size(620.0, 540.0)
        .on_navigation(|url| {
            url.scheme() == "http"
                && url.host_str() == Some("tauri.localhost")
                && url.port().is_none()
        });
    if settings {
        window
            .initialization_script("window.location.hash = 'configuracoes'")
            .build()?;
    } else {
        window.build()?;
    }
    Ok(())
}

fn report<T, E>(result: Result<T, E>) {
    if result.is_err() {
        eprintln!("Não foi possível concluir a ação do desktop.");
    }
}

fn finish(app: &AppHandle, restart: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let desktop = app.state::<Desktop>();
        report(desktop.stop().await);
        if let Ok(local) = desktop.local() {
            local.library.flush().await;
            if let Ok(mut lock) = local.lock.lock() {
                drop(lock.take());
            }
        }
        if restart {
            app.request_restart();
        } else {
            app.exit(0);
        }
    });
}

pub(crate) fn run() -> tauri::Result<()> {
    let app = tauri::Builder::default()
        .manage(Desktop::default())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            suggest_lan_ip,
            choose_files,
            choose_secret,
            cancel_secret,
            remove_file,
            set_shared,
            start_server,
            stop_server,
            pairing_invite,
            current_pairing,
            close_pairing,
            revoke_devices
        ])
        .setup(|app| {
            let open = MenuItem::with_id(app, "open", "Abrir", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Parar servidor LAN", true, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Configurações", true, None::<&str>)?;
            let restart = MenuItem::with_id(app, "restart", "Reiniciar", true, None::<&str>)?;
            let exit = MenuItem::with_id(app, "exit", "Encerrar", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &pause, &settings, &restart, &exit])?;
            let icon = app
                .default_window_icon()
                .ok_or("Ícone da bandeja indisponível.")?
                .clone();
            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("SkipSharer")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => report(show_window(app, false)),
                    "settings" => report(show_window(app, true)),
                    "pause" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            report(app.state::<Desktop>().stop().await);
                            if let Some(window) = app.get_webview_window(WINDOW) {
                                report(
                                    window.eval(
                                        "window.dispatchEvent(new Event('skipsharer-refresh'))",
                                    ),
                                );
                            }
                        });
                    }
                    "restart" => finish(app, true),
                    "exit" => finish(app, false),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        report(show_window(tray.app_handle(), false));
                    }
                })
                .build(app)?;
            show_window(app.handle(), false)?;
            load_local_state(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                report(window.destroy());
            }
        })
        .build(tauri::generate_context!())?;
    app.run(|_, event| {
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    Ok(())
}
