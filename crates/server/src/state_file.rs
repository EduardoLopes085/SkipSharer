use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
};

use axum::{Json, body::to_bytes, response::IntoResponse};
use serde::Serialize;

pub(crate) async fn json_bytes(value: impl Serialize, limit: usize) -> io::Result<Vec<u8>> {
    let response = Json(value).into_response();
    if !response.status().is_success() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "state serialization failed",
        ));
    }
    let bytes = to_bytes(response.into_body(), limit)
        .await
        .map_err(io::Error::other)?;
    Ok(bytes.to_vec())
}

pub(crate) fn read(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "state file too large",
        ));
    }
    Ok(Some(bytes))
}

pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let random = crate::sessions::random_token()
        .ok_or_else(|| io::Error::other("temporary file entropy"))?;
    let temporary = parent.join(format!(".write-{}", crate::sessions::encode(&random)));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        drop(fs::remove_file(temporary));
    }
    result
}
