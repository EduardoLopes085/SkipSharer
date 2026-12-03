use std::{
    fs,
    io::{self, Read},
    net::IpAddr,
    path::Path,
    sync::Arc,
};

use skipsharer_core::{
    paths::ShareablePath,
    windows::{protect_user_data, unprotect_user_data},
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        ServerConfig,
        client::verify_server_name,
        crypto::ring,
        pki_types::{CertificateDer, PrivateKeyDer, ServerName, pem::PemObject},
        server::ParsedCertificate,
    },
};

use crate::state_file;

const MAX_CHAIN: usize = 128 * 1024;
const MAX_KEY: usize = 32 * 1024;
const MAX_STORED: usize = MAX_CHAIN + MAX_KEY + 16 * 1024;
const MAGIC: &[u8] = b"SkipSharer TLS v1\0";

/// The HTTPS server identity loaded locally by the desktop.
#[derive(Clone)]
pub struct TlsIdentity {
    config: Arc<ServerConfig>,
    leaf: CertificateDer<'static>,
}

impl TlsIdentity {
    /// Validates selected PEM files and saves a DPAPI-protected copy.
    /// # Errors
    /// Returns an error for unsupported files, mismatched keys or failed storage.
    pub fn import(chain_path: &str, key_path: &str, store: &Path) -> io::Result<Self> {
        let chain = read_selected(chain_path, MAX_CHAIN)?;
        let mut key = read_selected(key_path, MAX_KEY)?;
        let identity = Self::parse(&chain, &key);
        let result = identity.and_then(|identity| {
            let mut bytes = MAGIC.to_vec();
            bytes.extend_from_slice(
                &u32::try_from(chain.len())
                    .map_err(io::Error::other)?
                    .to_le_bytes(),
            );
            bytes.extend_from_slice(&chain);
            bytes.extend_from_slice(&key);
            let sealed = protect_user_data(&mut bytes);
            bytes.fill(0);
            state_file::replace(store, &sealed?)?;
            Ok(identity)
        });
        key.fill(0);
        result
    }

    /// Loads the persisted identity. Absence means the HTTPS mode is unconfigured.
    /// # Errors
    /// Returns an error if an existing identity cannot be opened or verified.
    pub fn load(store: &Path) -> io::Result<Option<Self>> {
        let Some(mut sealed) = state_file::read(store, MAX_STORED)? else {
            return Ok(None);
        };
        let mut bytes = unprotect_user_data(&mut sealed)?;
        let result = unpack(&bytes).and_then(|(cert, key)| Self::parse(cert, key));
        bytes.fill(0);
        result.map(Some)
    }

    /// Removes the local copy of the identity.
    /// # Errors
    /// Returns an error if the persisted identity cannot be removed.
    pub fn remove(store: &Path) -> io::Result<()> {
        match fs::remove_file(store) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }

    fn parse(chain: &[u8], key: &[u8]) -> io::Result<Self> {
        let chain = CertificateDer::pem_slice_iter(chain)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid("invalid certificate PEM"))?;
        let leaf = chain
            .first()
            .cloned()
            .ok_or_else(|| invalid("missing certificate"))?;
        let key =
            PrivateKeyDer::from_pem_slice(key).map_err(|_| invalid("invalid private key PEM"))?;
        let mut config = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| invalid("unsupported TLS versions"))?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|_| invalid("certificate and private key do not match"))?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(Self {
            config: Arc::new(config),
            leaf,
        })
    }

    /// Checks whether the certificate identifies this IP, independently of client trust.
    pub fn accepts_ip(&self, ip: IpAddr) -> bool {
        ParsedCertificate::try_from(&self.leaf)
            .is_ok_and(|cert| verify_server_name(&cert, &ServerName::IpAddress(ip.into())).is_ok())
    }

    pub(crate) fn acceptor(&self) -> TlsAcceptor {
        TlsAcceptor::from(Arc::clone(&self.config))
    }
}

fn unpack(bytes: &[u8]) -> io::Result<(&[u8], &[u8])> {
    let body = bytes
        .strip_prefix(MAGIC)
        .ok_or_else(|| invalid("invalid TLS identity"))?;
    let (length, payload) = body
        .split_at_checked(4)
        .ok_or_else(|| invalid("truncated TLS identity"))?;
    let length = u32::from_le_bytes(
        length
            .try_into()
            .map_err(|_| invalid("invalid certificate size"))?,
    ) as usize;
    let (chain, key) = payload
        .split_at_checked(length)
        .ok_or_else(|| invalid("truncated certificate"))?;
    if chain.len() > MAX_CHAIN || key.len() > MAX_KEY {
        return Err(invalid("TLS identity too large"));
    }
    Ok((chain, key))
}

fn read_selected(path: &str, limit: usize) -> io::Result<Vec<u8>> {
    let (path, _) = ShareablePath::register(path).map_err(io::Error::other)?;
    let (file, _) = path.open().map_err(io::Error::other)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("TLS identity file too large"));
    }
    Ok(bytes)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
