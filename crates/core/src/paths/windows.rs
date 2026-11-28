use std::{
    error::Error,
    fmt,
    fs::{File, Metadata, OpenOptions},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use super::{WindowsPathError, validate_windows_path_syntax};

/// A file path admitted to the library after validation through an open handle.
#[derive(Clone)]
pub struct ShareablePath {
    canonical: PathBuf,
    display_name: String,
}

impl ShareablePath {
    /// Validates a manual selection, returning its resolved path and current metadata.
    ///
    /// # Errors
    ///
    /// Returns an error when the path fails validation or the file is unavailable.
    pub fn register(input: &str) -> Result<(Self, Metadata), WindowsFileError> {
        validate_windows_path_syntax(input).map_err(WindowsFileError::InvalidPath)?;
        let (_, metadata, canonical) = open_checked(Path::new(input))?;
        let display_name = canonical
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(WindowsFileError::InvalidResolvedPath)?
            .to_owned();
        Ok((
            Self {
                canonical,
                display_name,
            },
            metadata,
        ))
    }

    /// Opens the registered file and validates the same handle that will serve its bytes.
    ///
    /// # Errors
    ///
    /// Returns an error if the file is unavailable or resolves to a different path.
    pub fn open(&self) -> Result<(File, Metadata), WindowsFileError> {
        let (file, metadata, canonical) = open_checked(&self.canonical)?;
        if canonical != self.canonical {
            return Err(WindowsFileError::InvalidResolvedPath);
        }
        Ok((file, metadata))
    }

    /// Restores an already registered path without trusting its current target.
    ///
    /// # Errors
    /// Returns an error if the stored path or file name is invalid. Use
    /// [`Self::open`] to verify the file still resolves to the registered path.
    pub fn restore(input: &str) -> Result<Self, WindowsFileError> {
        validate_windows_path_syntax(input).map_err(WindowsFileError::InvalidPath)?;
        let canonical = PathBuf::from(input);
        let display_name = canonical
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(WindowsFileError::InvalidResolvedPath)?
            .to_owned();
        Ok(Self {
            canonical,
            display_name,
        })
    }

    /// Returns the registered path for the desktop history.
    pub fn stored_path(&self) -> &Path {
        &self.canonical
    }

    /// Returns only the final file name for a user-facing item.
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    /// Returns the Windows case-insensitive key for local duplicate detection.
    pub fn dedup_key(&self) -> String {
        self.canonical.to_string_lossy().to_lowercase()
    }
}

const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const FILE_SHARE_DELETE: u32 = 0x4;
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_ATTRIBUTE_DEVICE: u32 = 0x40;
const SECURITY_ANONYMOUS: u32 = 0;

/// A reason a file inspection could not be completed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsFileError {
    /// The original path failed syntax validation.
    InvalidPath(WindowsPathError),
    /// The file or an ancestor was missing.
    NotFound,
    /// The operating system did not grant read access.
    AccessDenied,
    /// The handle refers to a directory, device or reparse point.
    NotRegularFile,
    /// The canonical path cannot be represented as an accepted drive-letter path.
    InvalidResolvedPath,
    /// Opening, resolving or inspecting the file failed.
    Unavailable,
}

impl fmt::Display for WindowsFileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::InvalidPath(error) => return error.fmt(formatter),
            Self::NotFound => "arquivo não encontrado",
            Self::AccessDenied => "acesso ao arquivo negado",
            Self::NotRegularFile => "selecione um arquivo comum",
            Self::InvalidResolvedPath => "o caminho resolvido não é aceito",
            Self::Unavailable => "não foi possível inspecionar o arquivo",
        };
        formatter.write_str(message)
    }
}

impl Error for WindowsFileError {}

/// Returns the size in bytes of a manually selected Windows file.
///
/// The size and canonical path are obtained from the same open handle.
///
/// # Errors
///
/// Returns a [`WindowsFileError`] if the path or file cannot be inspected.
pub fn inspect_windows_file(input: &str) -> Result<u64, WindowsFileError> {
    ShareablePath::register(input).map(|(_, metadata)| metadata.len())
}

fn open_checked(path: &Path) -> Result<(File, Metadata, PathBuf), WindowsFileError> {
    let file = open_for_inspection(path).map_err(classify_io_error)?;
    let metadata = regular_file_metadata(&file)?;
    let final_path = skipsharer_windows_file::final_disk_path(&file).map_err(classify_io_error)?;
    // Canonicalize the existing handle and simplify its spelling without reopening the path.
    let canonical = dunce::simplified(&final_path);
    let canonical = canonical
        .to_str()
        .ok_or(WindowsFileError::InvalidResolvedPath)?;
    validate_windows_path_syntax(canonical).map_err(|_| WindowsFileError::InvalidResolvedPath)?;
    Ok((file, metadata, PathBuf::from(canonical)))
}

fn open_for_inspection(path: &Path) -> io::Result<File> {
    // Backup semantics lets us classify directories using metadata on the open handle.
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .security_qos_flags(SECURITY_ANONYMOUS)
        .open(path)
}

fn regular_file_metadata(file: &File) -> Result<Metadata, WindowsFileError> {
    let metadata = file.metadata().map_err(classify_io_error)?;
    if !metadata.is_file()
        || metadata.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE) != 0
    {
        return Err(WindowsFileError::NotRegularFile);
    }

    Ok(metadata)
}

fn classify_io_error(error: io::Error) -> WindowsFileError {
    match error.kind() {
        io::ErrorKind::NotFound => WindowsFileError::NotFound,
        io::ErrorKind::PermissionDenied => WindowsFileError::AccessDenied,
        _ => WindowsFileError::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, io, process};

    use super::open_for_inspection;

    #[test]
    fn open_handle_allows_rename_and_still_refers_to_the_original_file() -> io::Result<()> {
        let root = env::temp_dir().join(format!("skipsharer-handle-{}", process::id()));
        fs::create_dir(&root)?;
        let original = root.join("original.txt");
        let moved = root.join("renamed.txt");
        fs::write(&original, b"original")?;
        let opened = open_for_inspection(&original)?;
        fs::rename(&original, &moved)?;
        fs::write(&original, b"different")?;
        let length = opened.metadata()?.len();
        drop(opened);
        fs::remove_file(&original)?;
        fs::remove_file(&moved)?;
        fs::remove_dir(root)?;

        assert_eq!(length, 8);
        Ok(())
    }
}
