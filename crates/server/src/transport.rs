use std::{
    collections::HashMap,
    error::Error,
    fmt,
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    task::{Context, Poll},
    time::Duration,
};

use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use serde::Serialize;
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot},
    task::{JoinHandle, JoinSet},
    time::{self, Sleep},
};
use tokio_rustls::TlsAcceptor;

use crate::{
    devices::Devices,
    lan::{can_bind, private_peer},
    library::Library,
    routes::{self, HttpState, Peer, TransferMonitor},
    secrets::{SecretInvite, Secrets, Transfer},
    sessions::{Access, INVITE_TTL, IssuedInvite},
    tls::TlsIdentity,
};

const GLOBAL_CONNECTIONS: usize = 32;
const PEER_CONNECTIONS: usize = 6;
const DOWNLOADS: usize = 8;
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(60);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// A running read-only HTTP server owned by the desktop process.
pub struct LanServer {
    address: SocketAddr,
    secure: bool,
    access: Arc<Access>,
    secrets: Arc<Secrets>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

/// A single-use pairing invitation shown on the desktop.
#[derive(Serialize)]
pub struct PairingInvite {
    /// Six-digit PIN for entering on the library page.
    pub pin: String,
    /// Direct URL for sharing instead of typing a PIN.
    pub link: String,
    /// Lifetime of the invitation, in seconds.
    pub expires_in: u64,
    /// Time left in this invitation's current lifetime.
    pub remaining_ms: u64,
}

/// A server lifecycle operation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerError {
    /// The requested IP is outside the supported private address ranges.
    InvalidBindAddress,
    /// The configured certificate does not cover the listening address.
    CertificateAddressMismatch,
    /// The operating system could not bind the listener.
    Bind(io::ErrorKind),
    /// The server task or its state is unavailable.
    Unavailable,
}

impl fmt::Display for ServerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidBindAddress => "escolha um endereço privado da rede local",
            Self::CertificateAddressMismatch => "o certificado HTTPS não cobre o IP da rede local",
            Self::Bind(io::ErrorKind::AddrInUse) => "a porta do servidor já está em uso",
            Self::Bind(_) => "não foi possível iniciar o servidor nesse endereço",
            Self::Unavailable => "o servidor está indisponível",
        })
    }
}

impl Error for ServerError {}

impl LanServer {
    /// Starts the server on the selected private address.
    /// # Errors
    /// Returns an error if the IP is outside the LAN policy or the listener fails.
    pub async fn start(library: Library, address: SocketAddr) -> Result<Self, ServerError> {
        Self::start_with_devices(library, Devices::default(), address).await
    }

    /// Starts the LAN server with the provided device authorizations.
    /// # Errors
    /// Returns an error if the address cannot be used or the server fails to start.
    pub async fn start_with_devices(
        library: Library,
        devices: Devices,
        address: SocketAddr,
    ) -> Result<Self, ServerError> {
        Self::start_with_transport(library, devices, address, None).await
    }

    /// Starts the LAN server with optional HTTPS and transport-scoped authorizations.
    /// # Errors
    /// Returns an error if the address, TLS identity, listener or device registry is invalid.
    pub async fn start_with_transport(
        library: Library,
        devices: Devices,
        address: SocketAddr,
        tls: Option<TlsIdentity>,
    ) -> Result<Self, ServerError> {
        if !can_bind(address) {
            return Err(ServerError::InvalidBindAddress);
        }
        if tls
            .as_ref()
            .is_some_and(|tls| !tls.accepts_ip(address.ip()))
        {
            return Err(ServerError::CertificateAddressMismatch);
        }
        let listener = bind_listener(address)
            .await
            .map_err(|error| ServerError::Bind(error.kind()))?;
        let registry = devices.clone();
        let secure = tls.is_some();
        tokio::task::spawn_blocking(move || registry.activate_transport(secure))
            .await
            .map_err(|_| ServerError::Unavailable)?
            .map_err(|_| ServerError::Unavailable)?;
        Self::spawn(library, devices, listener, private_peer, tls)
    }

    fn spawn(
        library: Library,
        devices: Devices,
        listener: TcpListener,
        peer_policy: fn(IpAddr) -> Option<IpAddr>,
        tls: Option<TlsIdentity>,
    ) -> Result<Self, ServerError> {
        let address = listener
            .local_addr()
            .map_err(|error| ServerError::Bind(error.kind()))?;
        let secure = tls.is_some();
        let access = Arc::new(Access::new(devices, secure));
        let secrets = Arc::clone(&library.secrets);
        secrets.cancel().ok_or(ServerError::Unavailable)?;
        let router = routes::router(HttpState {
            bind: address,
            secure,
            library,
            access: Arc::clone(&access),
            downloads: Arc::new(Semaphore::new(DOWNLOADS)),
            thumbnails: Arc::default(),
        });
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run_listener(
            listener,
            router,
            stopped,
            peer_policy,
            tls.map(|tls| tls.acceptor()),
        ));
        Ok(Self {
            address,
            secure,
            access,
            secrets,
            stop,
            task,
        })
    }

    /// Returns the actual listening address.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Returns the browser origin for the selected transport.
    pub fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}", self.address)
    }

    /// Reports whether the listener task is still running.
    pub fn is_running(&self) -> bool {
        !self.task.is_finished()
    }

    /// Generates a new two-minute, single-use pairing URL for the desktop to display.
    /// # Errors
    /// Returns an error when the server or its credential store is unavailable.
    pub fn pairing_link(&self) -> Result<String, ServerError> {
        Ok(self.pairing_invite()?.link)
    }

    /// Issues a pairing PIN and URL that can be redeemed once between them.
    /// # Errors
    /// Returns an error when the server or its credential store is unavailable.
    pub fn pairing_invite(&self) -> Result<PairingInvite, ServerError> {
        if !self.is_running() {
            return Err(ServerError::Unavailable);
        }
        let invite = self.access.invite().ok_or(ServerError::Unavailable)?;
        Ok(self.pairing_details(invite))
    }

    /// Returns the current invitation, rotating an expired or redeemed code when enabled.
    /// # Errors
    /// Returns an error when credentials cannot be read or regenerated.
    pub fn current_pairing(&self) -> Result<Option<PairingInvite>, ServerError> {
        self.access
            .current_invite()
            .map(|invite| invite.map(|invite| self.pairing_details(invite)))
            .ok_or(ServerError::Unavailable)
    }

    /// Closes pairing and invalidates the current invitation.
    /// # Errors
    /// Returns an error when credentials cannot be updated.
    pub fn close_pairing(&self) -> Result<(), ServerError> {
        self.access
            .close_pairing()
            .then_some(())
            .ok_or(ServerError::Unavailable)
    }

    fn pairing_details(&self, invite: IssuedInvite) -> PairingInvite {
        PairingInvite {
            pin: invite.pin,
            link: format!("{}/pair/{}", self.origin(), invite.token),
            expires_in: INVITE_TTL.as_secs(),
            remaining_ms: invite.remaining_ms,
        }
    }

    /// Revokes existing device sessions and unused pairing links.
    /// # Errors
    /// Returns an error when the credential store is unavailable.
    pub fn revoke_devices(&self) -> Result<(), ServerError> {
        self.access
            .revoke()
            .then_some(())
            .ok_or(ServerError::Unavailable)
    }

    /// Returns the secret delivery currently available at this address.
    /// # Errors
    /// Returns an error if the secret store is unavailable.
    pub fn secret_invite(&self) -> Result<Option<SecretInvite>, ServerError> {
        self.secrets
            .invite(&self.origin())
            .ok_or(ServerError::Unavailable)
    }

    /// Cancels the active secret delivery, if any.
    /// # Errors
    /// Returns an error if the secret store is unavailable.
    pub fn cancel_secret(&self) -> Result<(), ServerError> {
        self.secrets.cancel().ok_or(ServerError::Unavailable)
    }

    /// Stops accepting connections and waits for active connections to close.
    /// # Errors
    /// Returns an error if the server task failed.
    pub async fn stop(self) -> Result<(), ServerError> {
        let cancelled = self.cancel_secret();
        drop(self.stop);
        self.task
            .await
            .map_err(|_| ServerError::Unavailable)?
            .map_err(|_| ServerError::Unavailable)?;
        cancelled
    }
}

async fn bind_listener(mut address: SocketAddr) -> io::Result<TcpListener> {
    match TcpListener::bind(address).await {
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            let Some(port) = address.port().checked_add(1) else {
                return Err(error);
            };
            address.set_port(port);
            TcpListener::bind(address).await
        }
        other => other,
    }
}

async fn run_listener(
    listener: TcpListener,
    router: Router,
    mut stop: oneshot::Receiver<()>,
    peer_policy: fn(IpAddr) -> Option<IpAddr>,
    tls: Option<TlsAcceptor>,
) -> io::Result<()> {
    let mut connections = JoinSet::new();
    let mut peers: HashMap<IpAddr, Weak<Semaphore>> = HashMap::new();

    loop {
        tokio::select! {
            biased;
            _ = &mut stop => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            accepted = listener.accept() => {
                let (socket, address) = match accepted {
                    Ok(accepted) => accepted,
                    Err(error) if matches!(error.kind(), io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted) => continue,
                    Err(error) => return Err(error),
                };
                let Some(peer) = peer_policy(address.ip()) else { continue };
                if connections.len() >= GLOBAL_CONNECTIONS { continue; }
                peers.retain(|_, permits| permits.strong_count() != 0);
                let permits = peers.get(&peer).and_then(Weak::upgrade).unwrap_or_else(|| {
                    let permits = Arc::new(Semaphore::new(PEER_CONNECTIONS));
                    peers.insert(peer, Arc::downgrade(&permits));
                    permits
                });
                let Ok(permit) = permits.try_acquire_owned() else { continue };
                let router = router.clone().layer(Extension(Peer(peer)));
                let tls = tls.clone();
                connections.spawn(async move {
                    let _permit = permit;
                    let socket = WriteTimeout { socket, waiting: None };
                    if let Some(tls) = tls {
                        if let Ok(Ok(socket)) = time::timeout(HEADER_TIMEOUT, tls.accept(socket)).await {
                            serve(socket, router).await;
                        }
                    } else {
                        serve(socket, router).await;
                    }
                });
            }
        }
    }

    drop(listener);
    if time::timeout(SHUTDOWN_GRACE, async {
        while connections.join_next().await.is_some() {}
    })
    .await
    .is_err()
    {
        connections.shutdown().await;
    }
    Ok(())
}

async fn serve(socket: impl AsyncRead + AsyncWrite + Unpin, router: Router) {
    let (send, mut receive) = oneshot::channel::<Transfer>();
    let router = router.layer(Extension(Arc::new(TransferMonitor(Mutex::new(Some(send))))));
    let connection = http1::Builder::new()
        .keep_alive(false)
        .max_headers(32)
        .max_buf_size(16 * 1024)
        .header_read_timeout(HEADER_TIMEOUT)
        .timer(TokioTimer::new())
        .serve_connection(TokioIo::new(socket), TowerToHyperService::new(router));
    tokio::pin!(connection);
    tokio::select! {
        transfer = &mut receive => {
            if let Ok(transfer) = transfer {
                let delivered = tokio::select! {
                    biased;
                    () = transfer.cancelled() => false,
                    result = &mut connection => result.is_ok(),
                };
                transfer.finish(delivered);
            } else {
                drop(connection.await);
            }
        }
        result = &mut connection => {
            // A short response can finish in the same poll that registers its transfer.
            if let Ok(transfer) = receive.try_recv() {
                transfer.finish(result.is_ok());
            }
        }
    }
}

struct WriteTimeout {
    socket: TcpStream,
    waiting: Option<Pin<Box<Sleep>>>,
}

impl AsyncRead for WriteTimeout {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_read(cx, buf)
    }
}

impl AsyncWrite for WriteTimeout {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        match Pin::new(&mut self.socket).poll_write(cx, data) {
            Poll::Ready(result) => {
                self.waiting = None;
                Poll::Ready(result)
            }
            Poll::Pending => {
                let timer = self
                    .waiting
                    .get_or_insert_with(|| Box::pin(time::sleep(WRITE_TIMEOUT)));
                if timer.as_mut().poll(cx).is_ready() {
                    Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "socket write stalled",
                    )))
                } else {
                    Poll::Pending
                }
            }
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.socket).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    async fn request(
        address: SocketAddr,
        method: &str,
        path: &str,
        headers: &str,
    ) -> io::Result<String> {
        String::from_utf8(request_bytes(address, method, path, headers).await?)
            .map_err(io::Error::other)
    }

    async fn request_bytes(
        address: SocketAddr,
        method: &str,
        path: &str,
        headers: &str,
    ) -> io::Result<Vec<u8>> {
        time::timeout(Duration::from_secs(3), async {
            let mut socket = TcpStream::connect(address).await?;
            socket
                .write_all(format!("{method} {path} HTTP/1.1\r\n{headers}\r\n").as_bytes())
                .await?;
            let mut response = Vec::new();
            socket.read_to_end(&mut response).await?;
            Ok(response)
        })
        .await?
    }

    fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
        response.split_once("\r\n\r\n")?.0.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then_some(value.trim())
        })
    }

    async fn begin_download(
        address: SocketAddr,
        path: &str,
        headers: &str,
    ) -> io::Result<TcpStream> {
        time::timeout(Duration::from_secs(3), async {
            let mut socket = TcpStream::connect(address).await?;
            socket
                .write_all(format!("GET {path} HTTP/1.1\r\n{headers}\r\n").as_bytes())
                .await?;
            let mut beginning = [0; 12];
            socket.read_exact(&mut beginning).await?;
            if &beginning != b"HTTP/1.1 200" {
                return Err(io::Error::other("download did not start"));
            }
            Ok(socket)
        })
        .await?
    }

    #[tokio::test]
    async fn real_http_flow_requires_pairing_lists_downloads_and_stops()
    -> Result<(), Box<dyn Error>> {
        let directory = env::temp_dir().join(format!("skipsharer-lan-{}", process::id()));
        fs::create_dir(&directory)?;
        let file = directory.join("relatório.txt");
        fs::write(&file, b"arquivo de teste")?;
        let path = file.to_str().ok_or("test path is not Unicode")?;
        let library = Library::default();
        let item = library.add_file(path.to_owned()).await?;
        assert_eq!(library.add_file(path.to_owned()).await?.id, item.id);

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let server = LanServer::spawn(library.clone(), Devices::default(), listener, Some, None)?;
        let address = server.address();
        let host = format!("Host: {address}\r\n");
        let page = request(address, "GET", "/", &host).await?;
        assert_eq!(
            header(&page, "content-type"),
            Some("text/html; charset=utf-8")
        );
        assert!(
            header(&page, "content-security-policy")
                .is_some_and(|value| value.contains("frame-ancestors 'none'"))
        );
        assert!(page.contains("Arquivos compartilhados"));
        assert!(!page.contains(&item.name));
        for (path, mime) in [
            ("/assets/mobile.css", "text/css; charset=utf-8"),
            ("/assets/mobile.js", "text/javascript; charset=utf-8"),
        ] {
            let asset = request(address, "GET", path, &host).await?;
            assert_eq!(header(&asset, "content-type"), Some(mime));
            assert_eq!(header(&asset, "x-content-type-options"), Some("nosniff"));
        }
        let denied = request(address, "GET", "/api/files", &host).await?;
        assert!(denied.starts_with("HTTP/1.1 401"));
        assert_eq!(header(&denied, "cache-control"), Some("no-store"));
        assert!(!denied.contains(&item.name));

        let wrong_host = request(address, "GET", "/api/files", "Host: example.com\r\n").await?;
        assert!(wrong_host.starts_with("HTTP/1.1 421"));
        let duplicate = request(address, "GET", "/api/files", &format!("{host}{host}")).await?;
        assert!(duplicate.starts_with("HTTP/1.1 421"));
        let rejected = request(address, "POST", "/api/files", &host).await?;
        assert!(rejected.starts_with("HTTP/1.1 405"));
        let body = request(
            address,
            "GET",
            "/api/files",
            &format!("{host}Content-Length: 1\r\n"),
        )
        .await?;
        assert!(body.starts_with("HTTP/1.1 400"));

        let first = server.pairing_invite()?;
        let link = first.link;
        let pair_path = link
            .strip_prefix(&format!("http://{address}"))
            .ok_or("invalid test link")?;
        let paired = request(address, "GET", pair_path, &host).await?;
        assert!(paired.starts_with("HTTP/1.1 303"));
        assert_eq!(header(&paired, "location"), Some("/"));
        assert_eq!(header(&paired, "referrer-policy"), Some("no-referrer"));
        let set_cookie = header(&paired, "set-cookie").ok_or("missing session cookie")?;
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Strict"));
        let (cookie, _) = set_cookie.split_once(';').ok_or("invalid session cookie")?;
        let headers = format!("{host}Cookie: {cookie}\r\n");
        let used = request(address, "GET", pair_path, &host).await?;
        assert!(used.starts_with("HTTP/1.1 401"));
        let used_pin = format!("{host}X-SkipSharer-PIN: {}\r\n", first.pin);
        assert!(
            request(address, "GET", "/pair", &used_pin)
                .await?
                .starts_with("HTTP/1.1 401")
        );
        let second = server.pairing_invite()?;
        let pin = format!("{host}X-SkipSharer-PIN: {}\r\n", second.pin);
        let paired = request(address, "GET", "/pair", &pin).await?;
        assert!(paired.starts_with("HTTP/1.1 204"));
        let (other_cookie, _) = header(&paired, "set-cookie")
            .and_then(|value| value.split_once(';'))
            .ok_or("missing session cookie")?;
        let other = format!("{host}Cookie: {other_cookie}\r\n");
        assert_ne!(cookie, other_cookie);
        assert!(library.create_secret(path.to_owned()).await.is_err());

        let secret_file = directory.join("só para o destinatário.txt");
        fs::write(&secret_file, b"entrega secreta")?;
        library
            .create_secret(
                secret_file
                    .to_str()
                    .ok_or("test path is not Unicode")?
                    .to_owned(),
            )
            .await?;
        assert!(
            library
                .add_file(secret_file.to_string_lossy().into_owned())
                .await
                .is_err()
        );
        let secret = server.secret_invite()?.ok_or("missing secret")?;
        let invitation = secret
            .link
            .as_deref()
            .and_then(|link| link.strip_prefix(&format!("http://{address}")))
            .ok_or("invalid secret link")?;
        let refused = request(address, "GET", "/secret/download", &headers).await?;
        assert!(refused.starts_with("HTTP/1.1 404"));
        let list = request(address, "GET", "/api/files", &other).await?;
        assert!(!list.contains(&secret.name));
        let claim = request(address, "GET", invitation, &host).await?;
        assert!(claim.starts_with("HTTP/1.1 303"));
        assert_eq!(header(&claim, "location"), Some("/secret"));
        let reclaimed = request(address, "GET", invitation, &other).await?;
        assert!(reclaimed.starts_with("HTTP/1.1 404"));
        assert_eq!(
            reclaimed.split_once("\r\n\r\n").map(|(_, body)| body),
            refused.split_once("\r\n\r\n").map(|(_, body)| body)
        );
        let (secret_cookie, _) = header(&claim, "set-cookie")
            .and_then(|value| value.split_once(';'))
            .ok_or("missing secret cookie")?;
        let recipient = format!("{host}Cookie: {secret_cookie}\r\n");
        assert!(
            request(address, "GET", "/api/files", &recipient)
                .await?
                .starts_with("HTTP/1.1 401")
        );
        assert!(
            request(address, "GET", "/secret", &recipient)
                .await?
                .contains("Baixar arquivo")
        );
        assert!(
            request(address, "GET", "/secret/download", &recipient)
                .await?
                .ends_with("\r\n\r\nentrega secreta")
        );
        assert!(
            request(address, "GET", "/secret/download", &recipient)
                .await?
                .starts_with("HTTP/1.1 404")
        );
        fs::remove_file(secret_file)?;

        let list = request(address, "GET", "/api/files", &headers).await?;
        assert!(list.starts_with("HTTP/1.1 200"));
        assert!(list.contains(&item.id.to_string()));
        assert!(list.contains(&item.name));
        assert!(!list.contains("skipsharer-lan-"));
        assert!(!list.contains("\"path\""));

        let target = format!("/download/{}", item.id);
        let missing_auth = request(address, "GET", &target, &host).await?;
        assert!(missing_auth.starts_with("HTTP/1.1 401"));
        let download = request(address, "GET", &target, &headers).await?;
        assert!(download.starts_with("HTTP/1.1 200"));
        assert_eq!(
            header(&download, "content-type"),
            Some("application/octet-stream")
        );
        assert!(
            header(&download, "content-disposition")
                .is_some_and(|header| header.starts_with("attachment;"))
        );
        assert!(download.ends_with("\r\n\r\narquivo de teste"));
        let tag = header(&download, "etag").ok_or("missing validator")?;
        assert_eq!(header(&download, "accept-ranges"), Some("bytes"));
        for (range, expected) in [("0-6", "arquivo"), ("11-", "teste"), ("-5", "teste")] {
            let part = request(
                address,
                "GET",
                &target,
                &format!("{headers}Range: bytes={range}\r\nIf-Range: {tag}\r\n"),
            )
            .await?;
            assert!(part.starts_with("HTTP/1.1 206"));
            assert_eq!(
                header(&part, "content-length"),
                Some(if range == "0-6" { "7" } else { "5" })
            );
            assert_eq!(
                part.split_once("\r\n\r\n").map(|(_, body)| body),
                Some(expected)
            );
        }
        let invalid = request(
            address,
            "GET",
            &target,
            &format!("{headers}Range: bytes=0-1,3-7\r\n"),
        )
        .await?;
        assert!(invalid.starts_with("HTTP/1.1 416"));
        assert_eq!(header(&invalid, "content-range"), Some("bytes */16"));
        let stale = request(
            address,
            "GET",
            &target,
            &format!("{headers}Range: bytes=11-\r\nIf-Range: \"old\"\r\n"),
        )
        .await?;
        assert!(stale.starts_with("HTTP/1.1 200"));
        assert!(stale.ends_with("\r\n\r\narquivo de teste"));

        // Publish another file while both browsers are already paired.
        let added = directory.join("segundo.txt");
        fs::write(&added, b"segundo arquivo")?;
        let added_item = library
            .add_file(added.to_str().ok_or("test path is not Unicode")?.to_owned())
            .await?;
        let added_path = format!("/download/{}", added_item.id);
        let slow_file = directory.join("lento.bin");
        fs::File::create(&slow_file)?.set_len(16 * 1024 * 1024)?;
        let slow = library
            .add_file(
                slow_file
                    .to_str()
                    .ok_or("test path is not Unicode")?
                    .to_owned(),
            )
            .await?;
        let slow_socket =
            begin_download(address, &format!("/download/{}", slow.id), &headers).await?;
        for device in [&headers, &other] {
            let list = request(address, "GET", "/api/files", device).await?;
            assert!(list.contains(&item.name));
            assert!(list.contains(&added_item.name));
        }
        let (one, two, three) = tokio::try_join!(
            request(address, "GET", &target, &headers),
            request(address, "GET", &target, &other),
            request(address, "GET", &added_path, &other),
        )?;
        assert!(one.ends_with("\r\n\r\narquivo de teste"));
        assert!(two.ends_with("\r\n\r\narquivo de teste"));
        assert!(three.ends_with("\r\n\r\nsegundo arquivo"));
        drop(slow_socket);
        assert!(library.remove(slow.id).await?);
        fs::remove_file(slow_file)?;

        assert!(library.set_shared(item.id, false).await?);
        assert_eq!(library.add_file(path.to_owned()).await?.id, item.id);
        for device in [&headers, &other] {
            let list = request(address, "GET", "/api/files", device).await?;
            assert!(!list.contains(&item.name));
            assert!(list.contains(&added_item.name));
            assert!(
                request(address, "GET", &target, device)
                    .await?
                    .starts_with("HTTP/1.1 404")
            );
            assert!(
                request(address, "GET", &added_path, device)
                    .await?
                    .ends_with("\r\n\r\nsegundo arquivo")
            );
        }
        assert!(library.remove(added_item.id).await?);
        fs::remove_file(added)?;
        assert!(library.set_shared(item.id, true).await?);

        fs::remove_file(&file)?;
        assert!(
            request(address, "GET", &target, &headers)
                .await?
                .starts_with("HTTP/1.1 404")
        );
        assert_eq!(library.list()?.len(), 0);
        fs::write(&file, b"restaurado")?;
        assert!(
            request(address, "GET", &target, &headers)
                .await?
                .ends_with("\r\n\r\nrestaurado")
        );
        assert!(library.remove(item.id).await?);
        assert!(file.exists());
        assert!(
            request(address, "GET", &target, &headers)
                .await?
                .starts_with("HTTP/1.1 404")
        );

        server.revoke_devices()?;
        assert!(
            request(address, "GET", "/api/files", &headers)
                .await?
                .starts_with("HTTP/1.1 401")
        );
        server.stop().await?;
        assert!(TcpStream::connect(address).await.is_err());
        fs::remove_file(file)?;
        fs::remove_dir(directory)?;
        Ok(())
    }

    #[tokio::test]
    async fn history_and_pairing_survive_restart_and_thumbnails_are_private()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let history = directory.path().join("history.json");
        let devices_path = directory.path().join("devices.dat");
        let picture = directory.path().join("photo.webp");
        let paused = directory.path().join("paused.png");
        let missing = directory.path().join("missing.jpg");
        let invalid = directory.path().join("invalid.png");
        let secret = directory.path().join("secret.txt");
        let pixels = image::RgbImage::from_pixel(640, 320, image::Rgb([36, 78, 176]));
        pixels.save(&picture)?;
        pixels.save(&paused)?;
        pixels.save(&missing)?;
        fs::write(&invalid, b"not an image")?;
        fs::write(&secret, b"private")?;
        let path_text = |path: std::path::PathBuf| -> Result<String, Box<dyn Error>> {
            path.into_os_string()
                .into_string()
                .map_err(|_| "invalid fixture path".into())
        };

        let library = Library::load(history.clone())?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let server = LanServer::spawn(
            library.clone(),
            Devices::load(devices_path.clone())?,
            listener,
            Some,
            None,
        )?;
        let inputs = [picture, paused, missing.clone(), invalid]
            .into_iter()
            .map(path_text)
            .collect::<Result<_, _>>()?;
        let items = library
            .add_files(inputs)
            .await
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        let [picture, paused, missing_item, invalid] = items.as_slice() else {
            return Err("fixture registration failed".into());
        };
        assert!(library.set_shared(paused.id, false).await?);
        library.create_secret(path_text(secret)?).await?;

        let address = server.address();
        let host = format!("Host: {address}\r\n");
        let pin = server.pairing_invite()?.pin;
        let response = request(
            address,
            "GET",
            "/pair",
            &format!("{host}X-SkipSharer-PIN: {pin}\r\n"),
        )
        .await?;
        let cookie = header(&response, "set-cookie")
            .and_then(|value| value.split_once(';'))
            .ok_or("no cookie")?
            .0
            .to_owned();
        server.stop().await?;
        fs::remove_file(&missing)?;

        let library = Library::load(history)?;
        assert_eq!(library.list_local()?.len(), 4);
        let listener = TcpListener::bind(address).await?;
        let server = LanServer::spawn(
            library,
            Devices::load(devices_path.clone())?,
            listener,
            Some,
            None,
        )?;
        assert!(server.secret_invite()?.is_none());
        let paired = format!("{host}Cookie: {cookie}\r\n");
        let listing = request(address, "GET", "/api/files", &paired).await?;
        assert!(listing.starts_with("HTTP/1.1 200"));
        assert!(listing.contains(&picture.id.to_string()) && listing.contains("\"thumb\":true"));
        assert!(!listing.contains(&paused.id.to_string()));
        assert!(!listing.contains(&missing_item.id.to_string()));
        let thumbnail = format!("/thumb/{}", picture.id);
        assert!(
            request(address, "GET", &thumbnail, &host)
                .await?
                .starts_with("HTTP/1.1 401")
        );
        let bytes = request_bytes(address, "GET", &thumbnail, &paired).await?;
        let separator = bytes
            .windows(4)
            .position(|slice| slice == b"\r\n\r\n")
            .ok_or("invalid response")?;
        let (head, body) = bytes
            .split_at_checked(separator + 4)
            .ok_or("invalid response")?;
        assert_eq!(
            header(std::str::from_utf8(head)?, "content-type"),
            Some("image/png")
        );
        let preview = image::load_from_memory_with_format(body, image::ImageFormat::Png)?;
        assert_eq!((preview.width(), preview.height()), (256, 128));
        for item in [paused, missing_item, invalid] {
            assert!(
                request(address, "GET", &format!("/thumb/{}", item.id), &paired)
                    .await?
                    .starts_with("HTTP/1.1 404")
            );
        }
        server.revoke_devices()?;
        assert!(
            request(address, "GET", "/api/files", &paired)
                .await?
                .starts_with("HTTP/1.1 401")
        );
        server.stop().await?;
        Ok(())
    }

    #[tokio::test]
    async fn interrupted_secret_can_resume_only_in_the_claiming_browser()
    -> Result<(), Box<dyn Error>> {
        let directory = env::temp_dir().join(format!("skipsharer-secret-{}", process::id()));
        fs::create_dir_all(&directory)?;
        let file = directory.join("private.bin");
        let total = 16 * 1024 * 1024;
        fs::File::create(&file)?.set_len(total)?;
        let library = Library::default();
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let server = LanServer::spawn(library.clone(), Devices::default(), listener, Some, None)?;
        let address = server.address();
        let host = format!("Host: {address}\r\n");
        library
            .create_secret(file.to_str().ok_or("invalid test path")?.to_owned())
            .await?;
        let invite = server
            .secret_invite()?
            .and_then(|invite| invite.link)
            .ok_or("missing invite")?;
        let route = invite
            .strip_prefix(&format!("http://{address}"))
            .ok_or("invalid invite")?;
        let claim = request(address, "GET", route, &host).await?;
        let cookie = header(&claim, "set-cookie")
            .and_then(|value| value.split_once(';'))
            .map(|(cookie, _)| cookie)
            .ok_or("missing recipient cookie")?;
        let recipient = format!("{host}Cookie: {cookie}\r\n");
        let mut download = begin_download(address, "/secret/download", &recipient).await?;
        let mut part = vec![0; 65_536];
        time::timeout(Duration::from_secs(3), download.read_exact(&mut part)).await??;
        drop(download);

        let outside = format!("{host}Range: bytes=1024-2047\r\n");
        assert!(
            request(address, "GET", "/secret/download", &outside)
                .await?
                .starts_with("HTTP/1.1 404")
        );
        let resume = format!("{recipient}Range: bytes=1024-2047\r\n");
        let continued = request(address, "GET", "/secret/download", &resume).await?;
        assert!(continued.starts_with("HTTP/1.1 206"));
        let range = format!("bytes 1024-2047/{total}");
        assert_eq!(header(&continued, "content-range"), Some(range.as_str()));
        assert!(server.secret_invite()?.is_some());
        server.cancel_secret()?;
        assert!(
            request(address, "GET", "/secret/download", &recipient)
                .await?
                .starts_with("HTTP/1.1 404")
        );
        server.stop().await?;
        fs::remove_file(file)?;
        fs::remove_dir(directory)?;
        Ok(())
    }

    #[tokio::test]
    async fn production_refuses_wildcard_and_loopback() -> Result<(), Box<dyn Error>> {
        for address in ["127.0.0.1:0", "0.0.0.0:0", "[::]:0", "8.8.8.8:0"] {
            assert!(matches!(
                LanServer::start(Library::default(), address.parse()?).await,
                Err(ServerError::InvalidBindAddress)
            ));
        }
        Ok(())
    }
}
