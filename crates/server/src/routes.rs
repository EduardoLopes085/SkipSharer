use std::{
    io::SeekFrom,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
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
    io::{AsyncReadExt, AsyncSeekExt},
    sync::{OwnedSemaphorePermit, Semaphore, oneshot},
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::{
    devices::SESSION_TTL, lan::host_matches, library::Library, ranges, secrets::Transfer,
    sessions::Access, thumbnails::Thumbnails,
};

const SESSION_COOKIE: &str = "skipsharer_session";
const SECRET_COOKIE: &str = "skipsharer_recipient";
const TLS_SESSION_COOKIE: &str = "__Host-skipsharer_session";
const TLS_SECRET_COOKIE: &str = "__Secure-skipsharer_recipient";
const BUFFER: usize = 64 * 1024;

#[derive(Clone)]
pub(crate) struct HttpState {
    pub(crate) bind: SocketAddr,
    pub(crate) secure: bool,
    pub(crate) library: Library,
    pub(crate) access: Arc<Access>,
    pub(crate) downloads: Arc<Semaphore>,
    pub(crate) thumbnails: Arc<Thumbnails>,
}

#[derive(Clone, Copy)]
pub(crate) struct Peer(pub(crate) IpAddr);

pub(crate) struct TransferMonitor(pub(crate) Mutex<Option<oneshot::Sender<Transfer>>>);

pub(crate) fn router(state: HttpState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/assets/mobile.css", get(mobile_style))
        .route("/assets/mobile.js", get(mobile_script))
        .route("/pair", get(pair_pin))
        .route("/pair/{token}", get(pair))
        .route("/api/files", get(list))
        .route("/thumb/{id}", get(thumbnail))
        .route("/download/{id}", get(download))
        .route("/secret", get(secret_page))
        .route("/secret/{token}", get(claim_secret))
        .route("/secret/download", get(download_secret))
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
        .is_some_and(|host| host_matches(host, state.bind, if state.secure { 443 } else { 80 }));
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
    let secure = state.secure;
    let Ok(Some(session)) =
        tokio::task::spawn_blocking(move || state.access.pair(peer.0, &token)).await
    else {
        return unauthorized();
    };
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, "/"),
            (header::SET_COOKIE, &session_cookie(&session, secure)),
        ],
    )
        .into_response()
}

async fn pair_pin(
    State(state): State<HttpState>,
    Extension(peer): Extension<Peer>,
    headers: HeaderMap,
) -> Response {
    // A cross-origin browser request cannot set this header without CORS.
    let mut pins = headers.get_all("x-skipsharer-pin").iter();
    let Some(pin) = pins
        .next()
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
    else {
        return unauthorized();
    };
    if pins.next().is_some() {
        return unauthorized();
    }
    let secure = state.secure;
    let Ok(Some(session)) =
        tokio::task::spawn_blocking(move || state.access.pair_pin(peer.0, &pin)).await
    else {
        return unauthorized();
    };
    (
        StatusCode::NO_CONTENT,
        [(header::SET_COOKIE, session_cookie(&session, secure))],
    )
        .into_response()
}

fn session_name(secure: bool) -> &'static str {
    if secure {
        TLS_SESSION_COOKIE
    } else {
        SESSION_COOKIE
    }
}

fn secret_name(secure: bool) -> &'static str {
    if secure {
        TLS_SECRET_COOKIE
    } else {
        SECRET_COOKIE
    }
}

fn secure_attribute(secure: bool) -> &'static str {
    if secure { "; Secure" } else { "" }
}

fn session_cookie(session: &str, secure: bool) -> String {
    format!(
        "{}={session}; HttpOnly; SameSite=Strict; Path=/; Max-Age={}{}",
        session_name(secure),
        SESSION_TTL.as_secs(),
        secure_attribute(secure),
    )
}

async fn list(headers: HeaderMap, State(state): State<HttpState>) -> Response {
    if !paired(&headers, &state) {
        return unauthorized();
    }
    match state.library.list() {
        Ok(items) => Json(items).into_response(),
        Err(_) => unavailable(),
    }
}

async fn thumbnail(
    headers: HeaderMap,
    State(state): State<HttpState>,
    Path(id): Path<String>,
) -> Response {
    if !paired(&headers, &state) {
        return unauthorized();
    }
    let Ok(id) = Uuid::parse_str(&id) else {
        return not_found();
    };
    match state.thumbnails.get(&state.library, id).await {
        Some(bytes) => ([(header::CONTENT_TYPE, "image/png")], bytes).into_response(),
        None => not_found(),
    }
}

async fn download(
    headers: HeaderMap,
    State(state): State<HttpState>,
    Path(id): Path<String>,
) -> Response {
    if !paired(&headers, &state) {
        return unauthorized();
    }
    let Ok(id) = Uuid::parse_str(&id) else {
        return not_found();
    };
    let Ok(permit) = Arc::clone(&state.downloads).try_acquire_owned() else {
        return download_busy();
    };
    let (item, file, metadata) = match state.library.open(id).await {
        Ok(Some(opened)) => opened,
        Ok(None) => return not_found(),
        Err(_) => return unavailable(),
    };
    let size = metadata.len();
    let version = ranges::file_version(&metadata, Some(id));
    let range = if ranges::if_range_matches(&headers, &version) {
        match ranges::requested(&headers, size) {
            Ok(range) => range,
            Err(()) => return ranges::unsatisfiable(size),
        }
    } else {
        None
    };
    let mut file = tokio::fs::File::from_std(file);
    if let Some(range) = range
        && range.start > 0
        && file.seek(SeekFrom::Start(range.start)).await.is_err()
    {
        return unavailable();
    }
    let mut response = attachment_response(
        file,
        &item.name,
        item.mime,
        range.map_or(size, ranges::ByteRange::length),
        permit,
        None,
    );
    ranges::set_headers(&mut response, &version, range, size);
    response
}

async fn claim_secret(State(state): State<HttpState>, Path(token): Path<String>) -> Response {
    let Some(recipient) = state.library.secrets.claim(&token) else {
        return not_found();
    };
    let cookie = format!(
        "{}={recipient}; HttpOnly; SameSite=Strict; Path=/secret{}",
        secret_name(state.secure),
        secure_attribute(state.secure)
    );
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, "/secret"), (header::SET_COOKIE, &cookie)],
    )
        .into_response()
}

async fn secret_page() -> Html<&'static str> {
    Html(include_str!("../../../web/secret.html"))
}

async fn download_secret(
    headers: HeaderMap,
    State(state): State<HttpState>,
    Extension(monitor): Extension<Arc<TransferMonitor>>,
) -> Response {
    let secrets = &state.library.secrets;
    let Some(key) =
        cookie(&headers, secret_name(state.secure)).filter(|key| secrets.claimed_by(key))
    else {
        return not_found();
    };
    let Ok(permit) = Arc::clone(&state.downloads).try_acquire_owned() else {
        return download_busy();
    };
    let Some(mut lease) = secrets.begin(key).await else {
        return not_found();
    };
    let name = lease.path.display_name().to_owned();
    let Ok(Ok((file, metadata))) = tokio::task::spawn_blocking(move || lease.path.open()).await
    else {
        return not_found();
    };
    let total = metadata.len();
    let version = ranges::file_version(&metadata, None);
    let can_resume = lease.offset > 0
        && lease.version == version
        && ranges::if_range_matches(&headers, &version);
    let range = if can_resume {
        match ranges::requested(&headers, total) {
            // A final range completes the delivery only if the prefix was already sent.
            Ok(range) => range.filter(|range| range.start <= lease.offset),
            Err(()) => return ranges::unsatisfiable(total),
        }
    } else {
        None
    };
    let start = range.map_or(0, |range| range.start);
    let length = range.map_or(total, ranges::ByteRange::length);
    let mut file = tokio::fs::File::from_std(file);
    if start > 0 && file.seek(SeekFrom::Start(start)).await.is_err() {
        return not_found();
    }
    let progress = lease.transfer.track(version.clone(), start, length, total);
    let sender = monitor.0.lock().ok().and_then(|mut sender| sender.take());
    if !sender.is_some_and(|sender| sender.send(lease.transfer).is_ok()) {
        return unavailable();
    }
    let mut response = attachment_response(
        file,
        &name,
        "application/octet-stream",
        length,
        permit,
        Some(progress),
    );
    ranges::set_headers(&mut response, &version, range, total);
    response
}

fn attachment_response(
    file: tokio::fs::File,
    name: &str,
    mime: &str,
    size: u64,
    permit: OwnedSemaphorePermit,
    progress: Option<Arc<AtomicU64>>,
) -> Response {
    let stream = ReaderStream::with_capacity(file.take(size), BUFFER);
    (
        [
            (header::CONTENT_TYPE, mime.to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
            (header::CONTENT_DISPOSITION, attachment(name)),
        ],
        Body::new(DownloadBody {
            body: Body::from_stream(stream),
            _permit: permit,
            progress,
        }),
    )
        .into_response()
}

struct DownloadBody {
    body: Body,
    _permit: OwnedSemaphorePermit,
    progress: Option<Arc<AtomicU64>>,
}

impl HttpBody for DownloadBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let frame = Pin::new(&mut self.body).poll_frame(cx);
        if let (Some(progress), Poll::Ready(Some(Ok(frame)))) = (&self.progress, &frame)
            && let Some(data) = frame.data_ref()
        {
            progress.fetch_add(data.len() as u64, Ordering::Relaxed);
        }
        frame
    }
}

fn paired(headers: &HeaderMap, state: &HttpState) -> bool {
    cookie(headers, session_name(state.secure))
        .is_some_and(|value| state.access.session_is_valid(value))
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut cookie = None;
    for header in headers.get_all(header::COOKIE) {
        let header = header.to_str().ok()?;
        for entry in header.split(';') {
            if let Some((key, value)) = entry.trim().split_once('=')
                && key == name
                && cookie.replace(value).is_some()
            {
                return None;
            }
        }
    }
    cookie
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

fn download_busy() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "2")],
        "Tente novamente em alguns segundos.",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::{attachment, session_cookie};

    #[test]
    fn https_cookie_is_host_only_and_disjoint_from_http() {
        let secure = session_cookie("test", true);
        assert!(secure.starts_with("__Host-skipsharer_session="));
        assert!(secure.contains("; Secure"));
        assert!(secure.contains("; HttpOnly"));
        assert!(secure.contains("; Path=/"));
        assert!(!secure.contains("Domain="));
        let plain = session_cookie("test", false);
        assert!(plain.starts_with("skipsharer_session="));
        assert!(!plain.contains("; Secure"));
    }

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
