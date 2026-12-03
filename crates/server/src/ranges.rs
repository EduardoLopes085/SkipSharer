use std::{fs::Metadata, os::windows::fs::MetadataExt};

use axum::{
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ByteRange {
    pub(crate) start: u64,
    end: u64,
}

impl ByteRange {
    pub(crate) fn length(self) -> u64 {
        self.end - self.start
    }
}

pub(crate) fn file_version(metadata: &Metadata, id: Option<Uuid>) -> String {
    let mut hash = Sha256::new();
    hash.update(id.unwrap_or_default().as_bytes());
    hash.update(metadata.file_size().to_le_bytes());
    hash.update(metadata.creation_time().to_le_bytes());
    hash.update(metadata.last_write_time().to_le_bytes());
    format!("\"{}\"", crate::sessions::encode(&hash.finalize().into()))
}

pub(crate) fn if_range_matches(headers: &HeaderMap, version: &str) -> bool {
    let mut values = headers.get_all(header::IF_RANGE).iter();
    let matched = values.next().is_none_or(|value| value == version);
    matched && values.next().is_none()
}

pub(crate) fn requested(headers: &HeaderMap, size: u64) -> Result<Option<ByteRange>, ()> {
    let mut values = headers.get_all(header::RANGE).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(());
    }
    parse(value.to_str().map_err(|_| ())?, size)
        .map(Some)
        .ok_or(())
}

fn parse(value: &str, size: u64) -> Option<ByteRange> {
    let (unit, value) = value.split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") || size == 0 {
        return None;
    }
    let (start, end) = value.split_once('-')?;
    if start.is_empty() {
        let suffix = decimal(end)?;
        return (suffix > 0).then_some(ByteRange {
            start: size.saturating_sub(suffix),
            end: size,
        });
    }
    let start = decimal(start)?;
    let end = if end.is_empty() {
        size
    } else {
        decimal(end)?.min(size.checked_sub(1)?).checked_add(1)?
    };
    (start < end).then_some(ByteRange { start, end })
}

fn decimal(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

pub(crate) fn unsatisfiable(size: u64) -> Response {
    (
        StatusCode::RANGE_NOT_SATISFIABLE,
        [(header::CONTENT_RANGE, format!("bytes */{size}"))],
    )
        .into_response()
}

pub(crate) fn set_headers(
    response: &mut Response,
    version: &str,
    range: Option<ByteRange>,
    total: u64,
) {
    let headers = response.headers_mut();
    if let Ok(tag) = version.parse() {
        headers.insert(header::ETAG, tag);
    }
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Some(range) = range {
        if let Ok(content_range) =
            format!("bytes {}-{}/{total}", range.start, range.end - 1).parse()
        {
            headers.insert(header::CONTENT_RANGE, content_range);
        }
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_ranges_handle_empty_files_invalid_numbers_and_u64_edges() {
        for value in [
            "bytes=-0",
            "bytes=+1-2",
            "bytes=5-2",
            "bytes=10-",
            "bytes=18446744073709551616-",
            "bytes=1-2,4-5",
            "items=1-2",
        ] {
            assert_eq!(parse(value, 10), None, "{value}");
        }
        assert_eq!(parse("bytes=0-", 0), None);
        assert_eq!(
            parse("bytes=-100", 10),
            Some(ByteRange { start: 0, end: 10 })
        );
        assert_eq!(
            parse("bytes=2-18446744073709551615", u64::MAX),
            Some(ByteRange {
                start: 2,
                end: u64::MAX
            })
        );
    }
}
