#![cfg(windows)]

use std::{
    fs, io,
    path::Path,
    process::{self, Command, Output},
};

fn inspect(path: &Path) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_skipsharer-inspect"))
        .arg(path)
        .output()
}

#[test]
fn inspector_reports_size_and_rejects_unusable_paths() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("skipsharer-inspect-{}", process::id()));
    fs::create_dir(&root)?;
    let file = root.join("relatório com espaços.txt");
    fs::write(&file, b"skipsharer")?;

    let accepted = inspect(&file)?;
    let directory = inspect(&root)?;
    let missing = inspect(&root.join("ausente.txt"))?;
    let stream = inspect(&root.join("relatório com espaços.txt:anexo"))?;

    fs::remove_file(file)?;
    fs::remove_dir(&root)?;

    assert!(accepted.status.success());
    assert!(String::from_utf8_lossy(&accepted.stdout).contains("10 bytes"));
    for (output, detail) in [
        (directory, "arquivo comum"),
        (missing, "não encontrado"),
        (stream, "fluxo alternativo"),
    ] {
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(detail), "{error}");
        assert!(!error.contains("skipsharer-inspect-"), "{error}");
    }

    Ok(())
}
