use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fmt,
    fs::Metadata,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use serde::{Deserialize, Serialize};
use skipsharer_core::{
    ShareStatus,
    paths::{ShareablePath, WindowsFileError},
};
use tokio::sync::OwnedMutexGuard;
use uuid::Uuid;

use crate::{secrets::Secrets, state_file, thumbnails};

const MAX_ITEMS: usize = 5_000;
const MAX_HISTORY_BYTES: usize = 50 * 1024 * 1024;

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

#[derive(Clone)]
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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct History<T = HistoryItem> {
    version: u32,
    items: Vec<T>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct HistoryItem {
    id: Uuid,
    path: PathBuf,
    size: u64,
    shared: bool,
}

/// The local library with optional on-disk history.
#[derive(Clone, Default)]
pub struct Library {
    entries: Arc<Mutex<Vec<Entry>>>,
    mutations: Arc<tokio::sync::Mutex<()>>,
    history: Option<Arc<PathBuf>>,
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
    /// The history could not be loaded or saved.
    Storage,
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
            Self::Storage => "não foi possível ler ou salvar o histórico da biblioteca",
            Self::Unavailable => "a biblioteca está indisponível",
        })
    }
}

impl Error for LibraryError {}

impl Library {
    /// Waits for a history write already scheduled on the blocking worker.
    pub async fn flush(&self) {
        drop(self.mutations.lock().await);
    }

    /// Loads the saved library and checks the availability of its registered files.
    /// # Errors
    /// Returns an error if the history and any backup cannot be read.
    pub fn load(history: PathBuf) -> Result<Self, LibraryError> {
        Self::load_profile(history, false).map(|(library, _)| library)
    }

    /// Recovers from a usable backup, or preserves unreadable data and starts empty.
    /// # Errors
    /// Returns an error for unsupported versions, ordinary I/O failures or failed preservation.
    pub fn load_recovering(history: PathBuf) -> Result<(Self, bool), LibraryError> {
        Self::load_profile(history, true)
    }

    fn load_profile(history: PathBuf, recover: bool) -> Result<(Self, bool), LibraryError> {
        let (items, recovered) =
            restore_history(&history, recover).map_err(|_| LibraryError::Storage)?;
        let mut keys = HashSet::new();
        let mut ids = HashSet::new();
        let entries = items
            .into_iter()
            .filter_map(|record| {
                let path = ShareablePath::restore(record.path.to_str()?).ok()?;
                let key = path.dedup_key();
                if record.id.get_version_num() != 4
                    || ids.contains(&record.id)
                    || !keys.insert(key.clone())
                {
                    return None;
                }
                ids.insert(record.id);
                let live = path.open().ok();
                let item = shared_item(
                    record.id,
                    &path,
                    live.as_ref()
                        .map_or(record.size, |(_, metadata)| metadata.len()),
                );
                Some(Entry {
                    item,
                    path,
                    key,
                    status: if live.is_some() {
                        ShareStatus::Active
                    } else {
                        ShareStatus::Missing
                    },
                    shared: record.shared,
                })
            })
            .collect();
        Ok((
            Self {
                entries: Arc::new(Mutex::new(entries)),
                history: Some(Arc::new(history)),
                ..Self::default()
            },
            recovered,
        ))
    }

    /// Registers a manually selected file. A duplicate keeps its original ID.
    /// # Errors
    /// Returns an error when validation or registration fails.
    pub async fn add_file(&self, input: String) -> Result<SharedItem, LibraryError> {
        self.add_files(vec![input])
            .await
            .pop()
            .ok_or(LibraryError::Unavailable)?
    }

    /// Registers a selection in a single history write and returns each file's result.
    pub async fn add_files(&self, inputs: Vec<String>) -> Vec<Result<SharedItem, LibraryError>> {
        let count = inputs.len();
        let Ok(paths) = tokio::task::spawn_blocking(move || {
            inputs
                .into_iter()
                .map(|path| ShareablePath::register(&path).map_err(LibraryError::File))
                .collect::<Vec<_>>()
        })
        .await
        else {
            return vec![Err(LibraryError::Unavailable); count];
        };
        let mutation = Arc::clone(&self.mutations).lock_owned().await;
        let Ok(before) = self.entries().map(|entries| entries.clone()) else {
            return vec![Err(LibraryError::Unavailable); count];
        };
        let mut after = before.clone();
        let mut results: Vec<_> = paths
            .into_iter()
            .map(|result| {
                result.and_then(|(path, metadata)| self.register_item(&mut after, path, &metadata))
            })
            .collect();
        if results.iter().any(Result::is_ok)
            && let Err(error) = self.commit(&before, after, mutation).await
        {
            for result in results.iter_mut().filter(|result| result.is_ok()) {
                *result = Err(error);
            }
        }
        results
    }

    fn register_item(
        &self,
        entries: &mut Vec<Entry>,
        path: ShareablePath,
        metadata: &Metadata,
    ) -> Result<SharedItem, LibraryError> {
        let key = path.dedup_key();
        if self
            .secrets
            .contains(&key)
            .ok_or(LibraryError::Unavailable)?
        {
            return Err(LibraryError::SharingConflict);
        }
        if let Some(entry) = entries.iter_mut().find(|entry| entry.key == key) {
            entry.item.size = metadata.len();
            entry.item.thumb = thumbnails::eligible(&entry.item.name, metadata.len());
            entry.status = ShareStatus::Active;
            return Ok(entry.item.clone());
        }
        if entries.len() == MAX_ITEMS {
            return Err(LibraryError::Full);
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|_| LibraryError::Unavailable)?;
        let item = shared_item(
            uuid::Builder::from_random_bytes(random).into_uuid(),
            &path,
            metadata.len(),
        );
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
        let _mutation = self.mutations.lock().await;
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
    pub async fn remove(&self, id: Uuid) -> Result<bool, LibraryError> {
        let mutation = Arc::clone(&self.mutations).lock_owned().await;
        let before = self.entries()?.clone();
        let mut after = before.clone();
        after.retain(|entry| entry.item.id != id);
        if before.len() == after.len() {
            return Ok(false);
        }
        self.commit(&before, after, mutation).await?;
        Ok(true)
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

    /// Checks registered paths from a blocking worker without rewriting the history.
    /// # Errors
    /// Returns an error if the library or its worker is unavailable.
    pub async fn revalidate(&self) -> Result<(), LibraryError> {
        let paths: Vec<_> = self
            .entries()?
            .iter()
            .map(|entry| (entry.item.id, entry.path.clone()))
            .collect();
        let mut checked = tokio::task::spawn_blocking(move || {
            paths
                .into_iter()
                .map(|(id, path)| (id, path.open().ok().map(|(_, metadata)| metadata.len())))
                .collect::<HashMap<_, _>>()
        })
        .await
        .map_err(|_| LibraryError::Unavailable)?;
        let _mutation = self.mutations.lock().await;
        for entry in self.entries()?.iter_mut() {
            if let Some(size) = checked.remove(&entry.item.id) {
                if let Some(size) = size {
                    entry.status = ShareStatus::Active;
                    entry.item.size = size;
                    entry.item.thumb = thumbnails::eligible(&entry.item.name, size);
                } else {
                    entry.status = ShareStatus::Missing;
                }
            }
        }
        Ok(())
    }

    /// Pauses or resumes sharing an existing entry without changing its identity.
    /// # Errors
    /// Returns an error if the library is unavailable.
    pub async fn set_shared(&self, id: Uuid, shared: bool) -> Result<bool, LibraryError> {
        let mutation = Arc::clone(&self.mutations).lock_owned().await;
        let before = self.entries()?.clone();
        let mut after = before.clone();
        let Some(entry) = after.iter_mut().find(|entry| entry.item.id == id) else {
            return Ok(false);
        };
        if entry.shared != shared {
            entry.shared = shared;
            self.commit(&before, after, mutation).await?;
        }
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
                entry.item.thumb = thumbnails::eligible(&entry.item.name, metadata.len());
                Ok(Some((entry.item.clone(), file, metadata)))
            }
            Err(_) => {
                entry.status = ShareStatus::Missing;
                Ok(None)
            }
        }
    }

    pub(crate) fn share_is_active(&self, id: Uuid) -> bool {
        self.entries().is_ok_and(|entries| {
            entries.iter().any(|entry| {
                entry.item.id == id && entry.shared && entry.status.is_eligible_for_listing()
            })
        })
    }

    fn entries(&self) -> Result<MutexGuard<'_, Vec<Entry>>, LibraryError> {
        self.entries.lock().map_err(|_| LibraryError::Unavailable)
    }

    async fn commit(
        &self,
        before: &[Entry],
        after: Vec<Entry>,
        mutation: OwnedMutexGuard<()>,
    ) -> Result<(), LibraryError> {
        if let Some(history) = self.history.clone() {
            let previous = to_history(before);
            let library = self.clone();
            return tokio::task::spawn_blocking(move || {
                let _mutation = mutation;
                let old = state_file::json_bytes(previous, MAX_HISTORY_BYTES)
                    .map_err(|_| LibraryError::Storage)?;
                let new = state_file::json_bytes(to_history(&after), MAX_HISTORY_BYTES)
                    .map_err(|_| LibraryError::Storage)?;
                if old != new {
                    state_file::replace(&history.with_extension("bak"), &old)
                        .map_err(|_| LibraryError::Storage)?;
                    state_file::replace(&history, &new).map_err(|_| LibraryError::Storage)?;
                }
                *library.entries()? = after;
                Ok(())
            })
            .await
            .map_err(|_| LibraryError::Storage)?;
        }
        *self.entries()? = after;
        drop(mutation);
        Ok(())
    }
}

fn shared_item(id: Uuid, path: &ShareablePath, size: u64) -> SharedItem {
    SharedItem {
        id,
        name: path.display_name().to_owned(),
        size,
        mime: "application/octet-stream",
        thumb: thumbnails::eligible(path.display_name(), size),
    }
}

fn restore_history(path: &Path, recover: bool) -> io::Result<(Vec<HistoryItem>, bool)> {
    let current = history_state(path)?;
    if let HistoryState::Items(items) = current {
        return Ok((items, false));
    }
    let backup_path = path.with_extension("bak");
    let backup = history_state(&backup_path)?;
    if matches!(
        (&current, &backup),
        (HistoryState::Missing, HistoryState::Missing)
    ) {
        return Ok((Vec::new(), false));
    }
    if recover && matches!(current, HistoryState::Invalid) {
        state_file::preserve_invalid(path, "history-invalid-")?;
    }
    match backup {
        HistoryState::Items(items) => Ok((items, true)),
        HistoryState::Invalid if recover => {
            state_file::preserve_invalid(&backup_path, "history-invalid-")?;
            Ok((Vec::new(), true))
        }
        HistoryState::Missing if recover => Ok((Vec::new(), true)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no readable history",
        )),
    }
}

enum HistoryState {
    Items(Vec<HistoryItem>),
    Missing,
    Invalid,
}

fn history_state(path: &Path) -> io::Result<HistoryState> {
    match read_history(path) {
        Ok(Some(items)) => Ok(HistoryState::Items(items)),
        Ok(None) => Ok(HistoryState::Missing),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => Ok(HistoryState::Invalid),
        Err(error) => Err(error),
    }
}

fn read_history(path: &Path) -> io::Result<Option<Vec<HistoryItem>>> {
    let bytes = state_file::read(path, MAX_HISTORY_BYTES)?;
    let Some(bytes) = bytes else { return Ok(None) };
    let history = serde_json::from_slice::<History<serde_json::Value>>(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if history.version != 1 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unsupported history version",
        ));
    }
    if history.items.len() > MAX_ITEMS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "too many history items",
        ));
    }
    Ok(Some(
        history
            .items
            .into_iter()
            .filter_map(|value| serde_json::from_value(value).ok())
            .collect(),
    ))
}

fn to_history(entries: &[Entry]) -> History {
    History {
        version: 1,
        items: entries
            .iter()
            .map(|entry| HistoryItem {
                id: entry.item.id,
                path: entry.path.stored_path().to_owned(),
                size: entry.item.size,
                shared: entry.shared,
            })
            .collect(),
    }
}

async fn register(input: String) -> Result<(ShareablePath, Metadata), LibraryError> {
    tokio::task::spawn_blocking(move || ShareablePath::register(&input))
        .await
        .map_err(|_| LibraryError::Unavailable)?
        .map_err(LibraryError::File)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn revalidation_updates_missing_files_without_removing_history()
    -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("test.txt");
        std::fs::write(&file, b"shared")?;
        let library = Library::default();
        library
            .add_file(file.to_str().ok_or("invalid test path")?.to_owned())
            .await?;
        std::fs::remove_file(&file)?;
        library.revalidate().await?;
        assert!(library.list()?.is_empty());
        assert_eq!(library.list_local()?.len(), 1);
        std::fs::write(&file, b"restored")?;
        library.revalidate().await?;
        assert_eq!(library.list()?.len(), 1);
        Ok(())
    }

    #[test]
    fn restore_preserves_invalid_data_and_refuses_to_replace_future_versions() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let history = directory.path().join("history.json");
        let backup = history.with_extension("bak");
        std::fs::write(&history, br#"{"version":1,"items":["#)?;
        std::fs::write(&backup, br#"{"version":1,"items":[]}"#)?;
        let (items, recovered) = restore_history(&history, true)?;
        assert!(recovered && items.is_empty());
        assert!(!history.exists());
        assert!(backup.exists());
        std::fs::write(&history, br#"{"version":2,"items":[]}"#)?;
        let result = restore_history(&history, true);
        assert_eq!(
            result.err().map(|error| error.kind()),
            Some(io::ErrorKind::Unsupported)
        );
        assert!(history.exists());
        Ok(())
    }
}
