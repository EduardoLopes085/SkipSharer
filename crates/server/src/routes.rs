use std::{
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use axum::{
    Json, Router,
    body::{Body, Bytes, HttpBody},
    extract::{Extension, Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use hyper::body::Frame;
use tokio::{
    io::AsyncReadExt,
    sync::{OwnedSemaphorePermit, Semaphore},
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::{
    lan::host_matches,
    library::Library,
    sessions::{Access, SESSION_TTL},
};

const SESSION_COOKIE: &str = "skipsharer_session";
const BUFFER: usize = 64 * 1024;

#[derive(Clone)]
pub(crate) struct HttpState {
    pub(crate) bind: SocketAddr,
    pub(crate) library: Library,
    pub(crate) access: Arc<Access>,
    pub(crate) downloads: Arc<Semaphore>,
}

#[derive(Clone, Copy)]
pub(crate) struct Peer(pub(crate) IpAddr);

pub(crate) fn router(state: HttpState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/mobile.css", get(mobile_style))
        .route("/assets/mobile.js", get(mobile_script))
        .route("/pair/{token}", get(pair))
        .route("/api/files", get(list))
        .route("/download/{id}", get(download))
        .fallback(|| async { not_found() })
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

async fn guard(
    State(state): State<HttpState>,
    Extension(peer): Extension<Peer>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let headers = request.headers();
    let mut hosts = headers.get_all(header::HOST).iter();
    let matched = hosts
        .next()
        .and_then(|host| host.to_str().ok())
        .is_some_and(|host| host_matches(host, state.bind));
    let mut lengths = headers.get_all(header::CONTENT_LENGTH).iter();
    let has_body = headers.contains_key(header::TRANSFER_ENCODING)
        || lengths.next().is_some_and(|length| length != "0")
        || lengths.next().is_some();
    let mut response = if !matched || hosts.next().is_some() || request.uri().authority().is_some()
    {
        (StatusCode::MISDIRECTED_REQUEST, "Endereço não aceito.").into_response()
    } else if !state.access.allow_request(peer.0) {
        (StatusCode::TOO_MANY_REQUESTS, "Tente novamente mais tarde.").into_response()
    } else if request.method() != Method::GET {
        (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "GET")],
            "Método não permitido.",
        )
            .into_response()
    } else if has_body {
        (StatusCode::BAD_REQUEST, "Requisição inválida.").into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cache-control", "no-store"),
        ("x-frame-options", "DENY"),
        ("cross-origin-resource-policy", "same-origin"),
        (
            "content-security-policy",
            "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'",
        ),
    ] {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        );
    }
    response
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../../../web/index.html"))
}

async fn mobile_style() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../../web/assets/mobile.css"),
    )
}

async fn mobile_script() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../../web/assets/mobile.js"),
    )
}

async fn pair(
    State(state): State<HttpState>,
    Extension(peer): Extension<Peer>,
    Path(token): Path<String>,
) -> Response {
    let Some(session) = state.access.pair(peer.0, &token) else {
        return unauthorized();
    };
    let cookie = format!(
        "{SESSION_COOKIE}={session}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}",
        SESSION_TTL.as_secs()
    );
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, "/"),
            (header::SET_COOKIE, cookie.as_str()),
        ],
    )
        .into_response()
}

async fn list(headers: HeaderMap, State(state): State<HttpState>) -> Response {
    if !paired(&headers, &state.access) {
        return unauthorized();
    }
    match state.library.list() {
        Ok(items) => Json(items).into_response(),
        Err(_) => unavailable(),
    }
}

async fn download(
    headers: HeaderMap,
    State(state): State<HttpState>,
    Path(id): Path<String>,
) -> Response {
    if !paired(&headers, &state.access) {
        return unauthorized();
    }
    let Ok(id) = Uuid::parse_str(&id) else {
        return not_found();
    };
    let Ok(permit) = Arc::clone(&state.downloads).try_acquire_owned() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "2")],
            "Tente novamente em alguns segundos.",
        )
            .into_response();
    };
    let (item, file, metadata) = match state.library.open(id).await {
        Ok(Some(opened)) => opened,
        Ok(None) => return not_found(),
        Err(_) => return unavailable(),
    };
    let size = metadata.len();
    let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(file).take(size), BUFFER);
    (
        [
            (header::CONTENT_TYPE, item.mime.to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
            (header::CONTENT_DISPOSITION, attachment(&item.name)),
        ],
        Body::new(DownloadBody {
            body: Body::from_stream(stream),
            _permit: permit,
        }),
    )
        .into_response()
}

struct DownloadBody {
    body: Body,
    _permit: OwnedSemaphorePermit,
}

impl HttpBody for DownloadBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }
}

fn paired(headers: &HeaderMap, access: &Access) -> bool {
    let mut cookie = None;
    for header in headers.get_all(header::COOKIE) {
        let Ok(header) = header.to_str() else {
            return false;
        };
        for entry in header.split(';') {
            if let Some((SESSION_COOKIE, value)) = entry.trim().split_once('=')
                && cookie.replace(value).is_some()
            {
                return false;
            }
        }
    }
    cookie.is_some_and(|value| access.session_is_valid(value))
}

fn attachment(name: &str) -> String {
    let mut fallback = String::new();
    let mut encoded = String::new();
    for ch in name
        .chars()
        .filter(|ch| !ch.is_control() && !matches!(ch, '/' | '\\'))
    {
        fallback.push(if ch.is_ascii() && !matches!(ch, '"' | '%') {
            ch
        } else {
            '_'
        });
        let mut bytes = [0; 4];
        for byte in ch.encode_utf8(&mut bytes).bytes() {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_') {
                encoded.push(char::from(byte));
            } else {
                encoded.push('%');
                encoded.push(hex(byte >> 4));
                encoded.push(hex(byte & 0x0f));
            }
        }
    }
    if fallback.is_empty() {
        fallback.push_str("arquivo");
        encoded.push_str("arquivo");
    }
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

fn hex(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'A' + (nibble - 10)),
    }
}

fn unauthorized() -> Response {
    (StatusCode::UNAUTHORIZED, "Acesso não autorizado.").into_response()
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Arquivo indisponível.").into_response()
}

fn unavailable() -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, "Serviço indisponível.").into_response()
}

#[cfg(test)]
mod tests {
    use super::attachment;

    #[test]
    fn attachment_encodes_unicode_and_blocks_header_delimiters() {
        assert_eq!(
            attachment("olá 📄.txt"),
            "attachment; filename=\"ol_ _.txt\"; filename*=UTF-8''ol%C3%A1%20%F0%9F%93%84.txt"
        );
        let header = attachment("a\r\n\"/\\.txt");
        assert!(!header.contains(['\r', '\n', '/', '\\']));
        assert!(header.ends_with("a%22.txt"));
    }
}
