//! The read-only Windows LAN server and its local administration API.

#![forbid(unsafe_code)]
#![cfg(windows)]

mod devices;
mod lan;
mod library;
mod network_config;
mod ranges;
mod routes;
mod secrets;
mod sessions;
mod state_file;
mod thumbnails;
mod tls;
mod transport;

pub use devices::{DeviceSummary, Devices};
pub use library::{Library, LibraryError, LocalItem, SharedItem};
pub use network_config::NetworkConfig;
pub use secrets::SecretInvite;
pub use tls::TlsIdentity;
pub use transport::{LanServer, PairingInvite, ServerError};
