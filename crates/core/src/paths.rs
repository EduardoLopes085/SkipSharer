//! Path validation rules for shared files.

use std::{error::Error, fmt};

#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::{ShareablePath, WindowsFileError, inspect_windows_file};

/// A reason a Windows path failed validation before filesystem access.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WindowsPathError {
    /// The input was empty.
    Empty,
    /// The path did not start at the root of a drive-letter namespace.
    NotDriveAbsolute,
    /// The path ended with a separator or was a drive root.
    MissingFileName,
    /// A component was `.` or `..`.
    Traversal,
    /// A component ended with a dot or space.
    TrailingDotOrSpace,
    /// A colon appeared outside the drive prefix.
    AlternateStream,
    /// A component used a reserved Windows device name.
    ReservedName,
    /// A component contained forbidden characters or used invalid extended syntax.
    InvalidComponent,
}

impl fmt::Display for WindowsPathError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "informe um caminho",
            Self::NotDriveAbsolute => "use um caminho absoluto com letra de unidade",
            Self::MissingFileName => "informe um caminho com nome de arquivo",
            Self::Traversal => "o caminho contém um componente de navegação",
            Self::TrailingDotOrSpace => "um componente do caminho termina com ponto ou espaço",
            Self::AlternateStream => "o caminho contém um fluxo alternativo",
            Self::ReservedName => "o caminho contém um nome reservado do Windows",
            Self::InvalidComponent => "o caminho contém um componente inválido",
        })
    }
}

impl Error for WindowsPathError {}

/// Validates the original spelling of a Windows path before normalization.
///
/// Accepts drive-absolute paths, including the extended drive-letter form.
/// A successful result only allows the candidate to proceed to filesystem checks.
///
/// # Errors
///
/// Returns the first [`WindowsPathError`] detected in the supplied path.
pub fn validate_windows_path_syntax(path: &str) -> Result<(), WindowsPathError> {
    if path.is_empty() {
        return Err(WindowsPathError::Empty);
    }

    let extended = path.strip_prefix(r"\\?\");
    let verbatim = extended.is_some();
    let is_separator = |character| character == '\\' || (!verbatim && character == '/');
    let Some((drive, rooted)) = extended.unwrap_or(path).split_once(':') else {
        return Err(WindowsPathError::NotDriveAbsolute);
    };
    if !matches!(drive.as_bytes(), [letter] if letter.is_ascii_alphabetic()) {
        return Err(WindowsPathError::NotDriveAbsolute);
    }

    let Some(components) = rooted.strip_prefix(is_separator) else {
        return Err(WindowsPathError::NotDriveAbsolute);
    };
    if components.is_empty() || components.ends_with(is_separator) {
        return Err(WindowsPathError::MissingFileName);
    }

    for component in components.split(is_separator) {
        if verbatim || !component.is_empty() {
            validate_component(component)?;
        }
    }

    Ok(())
}

fn validate_component(component: &str) -> Result<(), WindowsPathError> {
    if matches!(component, "." | "..") {
        return Err(WindowsPathError::Traversal);
    }
    if component.ends_with(['.', ' ']) {
        return Err(WindowsPathError::TrailingDotOrSpace);
    }
    if component.contains(':') {
        return Err(WindowsPathError::AlternateStream);
    }
    if component.is_empty()
        || component.chars().any(|character| {
            character.is_control() || matches!(character, '<' | '>' | '"' | '|' | '?' | '*' | '/')
        })
    {
        return Err(WindowsPathError::InvalidComponent);
    }
    if is_reserved_name(component) {
        return Err(WindowsPathError::ReservedName);
    }

    Ok(())
}

fn is_reserved_name(component: &str) -> bool {
    let stem = component
        .split_once('.')
        .map_or(component, |(stem, _)| stem)
        .trim_end_matches(' ');
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|name| stem.eq_ignore_ascii_case(name))
    {
        return true;
    }

    let mut characters = stem.chars();
    matches!(characters.next_back(), Some('1'..='9' | '¹' | '²' | '³'))
        && ["COM", "LPT"]
            .iter()
            .any(|prefix| characters.as_str().eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
mod tests {
    use super::{WindowsPathError, validate_windows_path_syntax};

    #[test]
    fn accepts_drive_absolute_paths_with_ordinary_names() {
        for path in [
            r"C:\Users\Eduardo\relatório 📄.pdf",
            "d:/arquivos/novo.txt",
            r"C:\dados\\backup.tar.gz",
            r"C:\.oculto\COM10.txt",
            r"\\?\C:\caminho longo\arquivo.txt",
        ] {
            assert_eq!(validate_windows_path_syntax(path), Ok(()), "{path:?}");
        }
    }

    #[test]
    fn rejects_empty_relative_and_non_drive_paths() {
        assert_eq!(
            validate_windows_path_syntax(""),
            Err(WindowsPathError::Empty)
        );

        for path in [
            "arquivo.txt",
            r"C:arquivo.txt",
            r"\dados\arquivo.txt",
            r"\\servidor\dados\arquivo.txt",
            "//servidor/dados/arquivo.txt",
            r"\\?\UNC\servidor\dados\arquivo.txt",
            r"\\.\PhysicalDrive0",
            r"\\.\pipe\teste",
            r"\\?\GLOBALROOT\Device\HarddiskVolume1\arquivo.txt",
            r"\\?\Volume{00000000-0000-0000-0000-000000000000}\arquivo.txt",
            r"CC:\arquivo.txt",
            r"É:\arquivo.txt",
        ] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::NotDriveAbsolute),
                "{path:?}"
            );
        }
    }

    #[test]
    fn rejects_paths_without_a_file_component() {
        for path in [r"C:\", r"C:\dados\", "C:/dados//", r"\\?\C:\"] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::MissingFileName),
                "{path:?}"
            );
        }
    }

    #[test]
    fn rejects_components_that_change_meaning_during_normalization() {
        for path in [r"C:\dados\..\arquivo.txt", "C:/dados/./arquivo.txt"] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::Traversal),
                "{path:?}"
            );
        }

        for path in [
            r"C:\dados.\arquivo.txt",
            r"C:\dados \arquivo.txt",
            "C:/arquivo.txt ",
            "C:/arquivo.",
        ] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::TrailingDotOrSpace),
                "{path:?}"
            );
        }

        for path in [r"\\?\C:\dados\\arquivo.txt", r"\\?\C:\dados/arquivo.txt"] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::InvalidComponent),
                "{path:?}"
            );
        }
    }

    #[test]
    fn rejects_reserved_names_in_files_and_ancestor_components() {
        for name in [
            "CON",
            "prn.txt",
            "Aux",
            "NUL.csv",
            "nUl .txt",
            "COM1",
            "com9.log",
            "LPT1",
            "lpt9.txt",
            "COM¹",
            "LPT².txt",
            "com³.log",
            "CONIN$",
            "CONOUT$",
        ] {
            for path in [
                format!(r"C:\dados\{name}"),
                format!(r"C:\{name}\arquivo.txt"),
            ] {
                assert_eq!(
                    validate_windows_path_syntax(&path),
                    Err(WindowsPathError::ReservedName),
                    "{path:?}"
                );
            }
        }
    }

    #[test]
    fn rejects_streams_and_invalid_characters() {
        for path in [
            r"C:\arquivo.txt:x",
            r"C:\arquivo.txt::$DATA",
            r"C:\dados:x\arquivo.txt",
        ] {
            assert_eq!(
                validate_windows_path_syntax(path),
                Err(WindowsPathError::AlternateStream),
                "{path:?}"
            );
        }

        for character in (0..=31)
            .filter_map(char::from_u32)
            .chain(['\u{7f}', '\u{85}', '<', '>', '"', '|', '?', '*'])
        {
            let path = format!("C:/arquivo{character}.txt");
            assert_eq!(
                validate_windows_path_syntax(&path),
                Err(WindowsPathError::InvalidComponent),
                "{path:?}"
            );
        }
    }

    #[test]
    fn error_messages_omit_the_submitted_path() {
        let outcome = validate_windows_path_syntax(r"C:\skipsharer-private-folder\nul.txt");
        assert!(
            matches!(outcome, Err(error) if !error.to_string().contains("skipsharer-private-folder"))
        );
    }
}
