//! The read-only Windows LAN server and its local administration API.

#![forbid(unsafe_code)]
#![cfg(windows)]

mod lan;
mod library;
mod routes;
mod sessions;
mod transport;

pub use library::{Library, LibraryError, LocalItem, SharedItem};
pub use transport::{LanServer, ServerError};
