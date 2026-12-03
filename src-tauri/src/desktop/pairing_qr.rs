use qrcode::{Color, QrCode};
use serde::Serialize;
use tauri::State;

use super::Desktop;
use skipsharer_server::LanServer;

#[derive(Serialize)]
pub(super) struct LibraryQr {
    origin: String,
    width: usize,
    modules: Vec<u8>,
}

#[tauri::command]
pub(super) fn library_qr(desktop: State<'_, Desktop>) -> Result<Option<LibraryQr>, String> {
    let origin = desktop
        .server()?
        .as_ref()
        .filter(|server| server.is_running())
        .map(LanServer::origin);
    origin.map(encode).transpose()
}

fn encode(origin: String) -> Result<LibraryQr, String> {
    let code = QrCode::new(origin.as_bytes())
        .map_err(|_| "Não foi possível gerar o QR Code da biblioteca.".to_owned())?;
    Ok(LibraryQr {
        origin,
        width: code.width(),
        modules: code
            .to_colors()
            .into_iter()
            .map(|color| u8::from(color == Color::Dark))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn builds_square_codes_for_http_and_https_addresses() -> Result<(), String> {
        for address in ["http://192.168.5.12:8788", "https://[fd00::1]:443"] {
            let code = encode(address.to_owned())?;
            assert_eq!(code.origin, address);
            assert_eq!(code.modules.len(), code.width * code.width);
            assert!(code.modules.contains(&0) && code.modules.contains(&1));
        }
        Ok(())
    }
}
