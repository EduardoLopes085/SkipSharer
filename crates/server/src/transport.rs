use std::{
    collections::HashMap,
    error::Error,
    fmt,
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::{Arc, Weak},
    task::{Context, Poll},
    time::Duration,
};

use axum::{Extension, Router};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{Semaphore, oneshot},
    task::{JoinHandle, JoinSet},
    time::{self, Sleep},
};

use crate::{
    lan::{can_bind, private_peer},
    library::Library,
    routes::{self, HttpState, Peer},
    sessions::Access,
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
    access: Arc<Access>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<io::Result<()>>,
}

/// A server lifecycle operation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerError {
    /// The requested IP is outside the supported private address ranges.
    InvalidBindAddress,
    /// The operating system could not bind the listener.
    Bind(io::ErrorKind),
    /// The server task or its state is unavailable.
    Unavailable,
}

impl fmt::Display for ServerError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidBindAddress => "escolha um endereço privado da rede local",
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
        if !can_bind(address) {
            return Err(ServerError::InvalidBindAddress);
        }
        let listener = bind_listener(address)
            .await
            .map_err(|error| ServerError::Bind(error.kind()))?;
        Self::spawn(library, listener, private_peer)
    }

    fn spawn(
        library: Library,
        listener: TcpListener,
        peer_policy: fn(IpAddr) -> Option<IpAddr>,
    ) -> Result<Self, ServerError> {
        let address = listener
            .local_addr()
            .map_err(|error| ServerError::Bind(error.kind()))?;
        let access = Arc::new(Access::default());
        let router = routes::router(HttpState {
            bind: address,
            library,
            access: Arc::clone(&access),
            downloads: Arc::new(Semaphore::new(DOWNLOADS)),
        });
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run_listener(listener, router, stopped, peer_policy));
        Ok(Self {
            address,
            access,
            stop,
            task,
        })
    }

    /// Returns the actual listening address.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// Reports whether the listener task is still running.
    pub fn is_running(&self) -> bool {
        !self.task.is_finished()
    }

    /// Generates a new two-minute, single-use pairing URL for the desktop to display.
    /// # Errors
    /// Returns an error when the server or its credential store is unavailable.
    pub fn pairing_link(&self) -> Result<String, ServerError> {
        if !self.is_running() {
            return Err(ServerError::Unavailable);
        }
        let token = self.access.invite().ok_or(ServerError::Unavailable)?;
        Ok(format!("http://{}/pair/{token}", self.address))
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

    /// Stops accepting connections and waits for active connections to close.
    /// # Errors
    /// Returns an error if the server task failed.
    pub async fn stop(self) -> Result<(), ServerError> {
        drop(self.stop);
        self.task
            .await
            .map_err(|_| ServerError::Unavailable)?
            .map_err(|_| ServerError::Unavailable)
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
                connections.spawn(async move {
                    let _permit = permit;
                    let result = http1::Builder::new()
                        .keep_alive(false)
                        .max_headers(32)
                        .max_buf_size(16 * 1024)
                        .header_read_timeout(HEADER_TIMEOUT)
                        .timer(TokioTimer::new())
                        .serve_connection(TokioIo::new(WriteTimeout { socket, waiting: None }), TowerToHyperService::new(router))
                        .await;
                    drop(result);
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
        time::timeout(Duration::from_secs(3), async {
            let mut socket = TcpStream::connect(address).await?;
            socket
                .write_all(format!("{method} {path} HTTP/1.1\r\n{headers}\r\n").as_bytes())
                .await?;
            let mut response = Vec::new();
            socket.read_to_end(&mut response).await?;
            String::from_utf8(response).map_err(io::Error::other)
        })
        .await?
    }

    fn header<'a>(response: &'a str, name: &str) -> Option<&'a str> {
        response.split_once("\r\n\r\n")?.0.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then_some(value.trim())
        })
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
        let server = LanServer::spawn(library.clone(), listener, Some)?;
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

        let link = server.pairing_link()?;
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

        assert!(library.set_shared(item.id, false)?);
        assert_eq!(library.add_file(path.to_owned()).await?.id, item.id);
        assert!(
            request(address, "GET", "/api/files", &headers)
                .await?
                .ends_with("\r\n\r\n[]")
        );
        assert!(
            request(address, "GET", &target, &headers)
                .await?
                .starts_with("HTTP/1.1 404")
        );
        assert!(library.set_shared(item.id, true)?);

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
        assert!(library.remove(item.id)?);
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
