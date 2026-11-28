use std::{
    collections::VecDeque,
    fs::File,
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use axum::body::Bytes;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use tokio::{sync::Semaphore, time::timeout};
use uuid::Uuid;

use crate::Library;

const MAX_SOURCE: u64 = 8 * 1024 * 1024;
const MAX_EDGE: u32 = 4096;
const MAX_DECODED: u64 = 64 * 1024 * 1024;
const EDGE: u32 = 256;
const CACHE_ENTRIES: usize = 24;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Key {
    id: Uuid,
    size: u64,
    modified: SystemTime,
}

pub(crate) struct Thumbnails {
    cache: Mutex<VecDeque<(Key, Bytes)>>,
    workers: Arc<Semaphore>,
}

impl Default for Thumbnails {
    fn default() -> Self {
        Self {
            cache: Mutex::new(VecDeque::new()),
            workers: Arc::new(Semaphore::new(2)),
        }
    }
}

impl Thumbnails {
    pub(crate) async fn get(&self, library: &Library, id: Uuid) -> Option<Bytes> {
        let (item, file, metadata) = library.open(id).await.ok()??;
        let format = format(&item.name).filter(|_| item.thumb)?;
        let key = Key {
            id,
            size: metadata.len(),
            modified: metadata.modified().ok()?,
        };
        if let Some(bytes) = self.cached(key) {
            return Some(bytes);
        }
        let permit = timeout(
            Duration::from_secs(6),
            Arc::clone(&self.workers).acquire_owned(),
        )
        .await
        .ok()?
        .ok()?;
        if let Some(bytes) = self.cached(key) {
            return library.share_is_active(id).then_some(bytes);
        }
        let bytes = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            thumbnail_png(file, format)
        })
        .await
        .ok()??;
        if !library.share_is_active(id) {
            return None;
        }
        let mut cache = self.cache.lock().ok()?;
        cache.retain(|(existing, _)| existing.id != id);
        if cache.len() >= CACHE_ENTRIES {
            cache.pop_back();
        }
        cache.push_front((key, bytes.clone()));
        Some(bytes)
    }

    fn cached(&self, key: Key) -> Option<Bytes> {
        let mut cache = self.cache.lock().ok()?;
        let index = cache.iter().position(|(existing, _)| *existing == key)?;
        let (_, data) = cache.remove(index)?;
        cache.push_front((key, data.clone()));
        Some(data)
    }
}

pub(crate) fn eligible(name: &str, size: u64) -> bool {
    size <= MAX_SOURCE && format(name).is_some()
}

fn format(name: &str) -> Option<ImageFormat> {
    match Path::new(name)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => Some(ImageFormat::Jpeg),
        "png" => Some(ImageFormat::Png),
        "webp" => Some(ImageFormat::WebP),
        _ => None,
    }
}

fn thumbnail_png(file: File, format: ImageFormat) -> Option<Bytes> {
    let mut source = Vec::new();
    file.take(MAX_SOURCE + 1).read_to_end(&mut source).ok()?;
    if source.len() as u64 > MAX_SOURCE || image::guess_format(&source).ok()? != format {
        return None;
    }
    let mut reader = ImageReader::with_format(Cursor::new(source), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_EDGE);
    limits.max_image_height = Some(MAX_EDGE);
    limits.max_alloc = Some(MAX_DECODED);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if width > MAX_EDGE || height > MAX_EDGE || decoder.total_bytes() > MAX_DECODED {
        return None;
    }
    let orientation = decoder.orientation().ok();
    let mut preview = DynamicImage::from_decoder(decoder)
        .ok()?
        .thumbnail(EDGE, EDGE);
    if let Some(orientation) = orientation {
        preview.apply_orientation(orientation);
    }
    let mut output = Cursor::new(Vec::new());
    preview.write_to(&mut output, ImageFormat::Png).ok()?;
    Some(Bytes::from(output.into_inner()))
}
