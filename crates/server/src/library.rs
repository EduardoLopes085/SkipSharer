use std::{
    error::Error,
    fmt,
    fs::Metadata,
    sync::{Arc, Mutex, MutexGuard},
};

use serde::Serialize;
use skipsharer_core::{
    ShareStatus,
    paths::{ShareablePath, WindowsFileError},
};
use uuid::Uuid;

use crate::secrets::Secrets;

const MAX_ITEMS: usize = 5_000;

/// Metadata available to the desktop and to authorized LAN clients.
#[derive(Clone, Debug, Serialize)]
pub struct SharedItem {
    /// Identifier used by the download route.
    pub id: Uuid,
    /// File name without its directory.
    pub name: String,
    /// Last known length in bytes.
    pub size: u64,
    /// Safe MIME type for the download.
    pub mime: &'static str,
    /// Whether a thumbnail is available.
    pub thumb: bool,
}

struct Entry {
    item: SharedItem,
    path: ShareablePath,
    key: String,
    status: ShareStatus,
    shared: bool,
}

/// Library state rendered by the local desktop, including paused or missing items.
#[derive(Serialize)]
pub struct LocalItem {
    #[serde(flatten)]
    item: SharedItem,
    shared: bool,
    available: bool,
}

/// The local library, retained across LAN server restarts within the same process.
#[derive(Clone, Default)]
pub struct Library {
    entries: Arc<Mutex<Vec<Entry>>>,
    pub(crate) secrets: Arc<Secrets>,
}

/// A local administration operation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LibraryError {
    /// The chosen file failed validation.
    File(WindowsFileError),
    /// The maximum number of entries is already registered.
    Full,
    /// The selected file already belongs to a different sharing mode.
    SharingConflict,
    /// A secret delivery is still active.
    SecretActive,
    /// The library or its worker is unavailable.
    Unavailable,
}

impl fmt::Display for LibraryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::File(error) => return error.fmt(formatter),
            Self::Full => "a biblioteca atingiu o limite de itens",
            Self::SharingConflict => {
                "remova o arquivo do compartilhamento atual antes de mudar para outro modo"
            }
            Self::SecretActive => "conclua ou cancele o envio secreto atual primeiro",
            Self::Unavailable => "a biblioteca está indisponível",
        })
    }
}

impl Error for LibraryError {}

impl Library {
    /// Registers a manually selected file. A duplicate keeps its original ID.
    /// # Errors
    /// Returns an error when validation or registration fails.
    pub async fn add_file(&self, input: String) -> Result<SharedItem, LibraryError> {
        let (path, metadata) = register(input).await?;
        let key = path.dedup_key();
        let mut entries = self.entries()?;
        if self
            .secrets
            .contains(&key)
            .ok_or(LibraryError::Unavailable)?
        {
            return Err(LibraryError::SharingConflict);
        }
        if let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) {
            entry.item.size = metadata.len();
            entry.status = ShareStatus::Active;
            return Ok(entry.item.clone());
        }
        if entries.len() == MAX_ITEMS {
            return Err(LibraryError::Full);
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| LibraryError::Unavailable)?;
        let item = SharedItem {
            id: uuid::Builder::from_random_bytes(random).into_uuid(),
            name: path.display_name().to_owned(),
            size: metadata.len(),
            mime: "application/octet-stream",
            thumb: false,
        };
        if entries.iter().any(|entry| entry.item.id == item.id) {
            return Err(LibraryError::Unavailable);
        }
        entries.push(Entry {
            item: item.clone(),
            path,
            key,
            status: ShareStatus::Active,
            shared: true,
        });
        Ok(item)
    }

    /// Registers a file for a separate, in-memory secret delivery.
    /// # Errors
    /// Returns an error for an invalid file, a sharing conflict, or an active secret.
    pub async fn create_secret(&self, input: String) -> Result<(), LibraryError> {
        let (path, _) = register(input).await?;
        let key = path.dedup_key();
        let entries = self.entries()?;
        if entries.iter().any(|entry| entry.key == key) {
            return Err(LibraryError::SharingConflict);
        }
        self.secrets
            .create(path, key)
            .ok_or(LibraryError::Unavailable)?
            .then_some(())
            .ok_or(LibraryError::SecretActive)
    }

    /// Removes an entry and leaves its file on disk.
    /// # Errors
    /// Returns an error if the library is unavailable.
    pub fn remove(&self, id: Uuid) -> Result<bool, LibraryError> {
        let mut entries = self.entries()?;
        let size = entries.len();
        entries.retain(|entry| entry.item.id != id);
        Ok(entries.len() != size)
    }

    /// Returns active entries in reverse order of registration.
    /// # Errors
    /// Returns an error if the library is unavailable.
    pub fn list(&self) -> Result<Vec<SharedItem>, LibraryError> {
        Ok(self
            .entries()?
            .iter()
            .rev()
            .filter(|entry| entry.shared && entry.status.is_eligible_for_listing())
            .map(|entry| entry.item.clone())
            .collect())
    }

    /// Returns every entry for local administration.
    /// # Errors
    /// Returns an error if the library is unavailable.
    pub fn list_local(&self) -> Result<Vec<LocalItem>, LibraryError> {
        Ok(self
            .entries()?
            .iter()
            .rev()
            .map(|entry| LocalItem {
                item: entry.item.clone(),
                shared: entry.shared,
                available: entry.status.is_eligible_for_listing(),
            })
            .collect())
    }

    /// Pauses or resumes sharing an existing entry without changing its identity.
    /// # Errors
    /// Returns an error if the library is unavailable.
    pub fn set_shared(&self, id: Uuid, shared: bool) -> Result<bool, LibraryError> {
        let mut entries = self.entries()?;
        let Some(entry) = entries.iter_mut().find(|entry| entry.item.id == id) else {
            return Ok(false);
        };
        entry.shared = shared;
        Ok(true)
    }

    pub(crate) async fn open(
        &self,
        id: Uuid,
    ) -> Result<Option<(SharedItem, std::fs::File, Metadata)>, LibraryError> {
        let path = self
            .entries()?
            .iter()
            .find(|entry| entry.item.id == id && entry.shared)
            .map(|entry| entry.path.clone());
        let Some(path) = path else { return Ok(None) };
        let result = tokio::task::spawn_blocking(move || path.open())
            .await
            .map_err(|_| LibraryError::Unavailable)?;
        let mut entries = self.entries()?;
        let Some(entry) = entries
            .iter_mut()
            .find(|entry| entry.item.id == id && entry.shared)
        else {
            return Ok(None);
        };
        match result {
            Ok((file, metadata)) => {
                entry.status = ShareStatus::Active;
                entry.item.size = metadata.len();
                Ok(Some((entry.item.clone(), file, metadata)))
            }
            Err(_) => {
                entry.status = ShareStatus::Missing;
                Ok(None)
            }
        }
    }

    fn entries(&self) -> Result<MutexGuard<'_, Vec<Entry>>, LibraryError> {
        self.entries.lock().map_err(|_| LibraryError::Unavailable)
    }
}

async fn register(input: String) -> Result<(ShareablePath, Metadata), LibraryError> {
    tokio::task::spawn_blocking(move || ShareablePath::register(&input))
        .await
        .map_err(|_| LibraryError::Unavailable)?
        .map_err(LibraryError::File)
}
