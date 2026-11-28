//! The read-only Windows LAN server and its local administration API.

#![forbid(unsafe_code)]
#![cfg(windows)]

mod devices;
mod lan;
mod library;
mod routes;
mod secrets;
mod sessions;
mod state_file;
mod thumbnails;
mod transport;

pub use devices::Devices;
pub use library::{Library, LibraryError, LocalItem, SharedItem};
pub use secrets::SecretInvite;
pub use transport::{LanServer, PairingInvite, ServerError};
