use std::{ffi::c_void, ptr::{self, NonNull}};

use windows_sys::{
    Win32::{
        Graphics::GdiPlus::{
            GdipDisposeImage, GdipGetImageHeight, GdipGetImageThumbnail, GdipGetImageWidth,
            GdipLoadImageFromStream, GdipSaveImageToStream, GdiplusShutdown, GdiplusStartup,
            GdiplusStartupInput, GpImage,
        },
        UI::Shell::{IStream_Read, IStream_Reset, IStream_Size, SHCreateMemStream},
    },
    core::GUID,
};

/// Maximum encoded size of an image admitted to thumbnail generation.
pub const MAX_THUMBNAIL_INPUT: u64 = 8 * 1024 * 1024;
const MAX_EDGE: u32 = 4096;
const THUMB_EDGE: u32 = 256;
const MAX_OUTPUT: u64 = 512 * 1024;
const PNG_ENCODER: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);

/// Generates a small PNG from a bounded, supported JPEG or PNG input.
pub fn thumbnail_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() as u64 > MAX_THUMBNAIL_INPUT
        || !dimensions(bytes).is_some_and(valid_dimensions)
    {
        return None;
    }
    let _gdiplus = GdiPlus::start()?;
    let input = Stream::new(bytes)?;
    let mut image = ptr::null_mut();
    // SAFETY: The input is a live IStream and stays live until the image is disposed.
    if unsafe { GdipLoadImageFromStream(input.0.as_ptr(), &mut image) } != 0 {
        return None;
    }
    let image = Image(NonNull::new(image)?);
    let (mut width, mut height) = (0, 0);
    // SAFETY: The image is live and both out parameters are mutable u32 values.
    let dimensions_ok = unsafe {
        GdipGetImageWidth(image.0.as_ptr(), &mut width) == 0
            && GdipGetImageHeight(image.0.as_ptr(), &mut height) == 0
    };
    if !dimensions_ok || !valid_dimensions((width, height)) {
        return None;
    }
    let edge = width.max(height);
    let target = edge.min(THUMB_EDGE);
    let mut thumbnail = ptr::null_mut();
    // SAFETY: The source is live, the destination is a writable out parameter,
    // and dimensions are nonzero and at most THUMB_EDGE. No callback is used.
    let scaled = unsafe {
        GdipGetImageThumbnail(
            image.0.as_ptr(),
            (width * target / edge).max(1),
            (height * target / edge).max(1),
            &mut thumbnail,
            0,
            ptr::null_mut(),
        )
    };
    if scaled != 0 {
        return None;
    }
    let thumbnail = Image(NonNull::new(thumbnail)?);
    let output = Stream::new(&[])?;
    // SAFETY: The scaled image and output stream are live. The constant selects
    // the built-in PNG encoder and a null pointer requests default parameters.
    if unsafe {
        GdipSaveImageToStream(thumbnail.0.as_ptr(), output.0.as_ptr(), &PNG_ENCODER, ptr::null())
    } != 0 {
        return None;
    }
    output.read()
}

struct GdiPlus(usize);

impl GdiPlus {
    fn start() -> Option<Self> {
        let config = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..GdiplusStartupInput::default()
        };
        let mut token = 0;
        // SAFETY: Both arguments have the documented types; the optional output is unused.
        (unsafe { GdiplusStartup(&mut token, &config, ptr::null_mut()) } == 0).then_some(Self(token))
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        // SAFETY: This token was obtained from GdiplusStartup and outlives all GDI+ images.
        unsafe { GdiplusShutdown(self.0) }
    }
}

struct Image(NonNull<GpImage>);

impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: This wrapper owns the GDI+ image returned by a successful call.
        unsafe { GdipDisposeImage(self.0.as_ptr()) };
    }
}

struct Stream(NonNull<c_void>);

impl Stream {
    fn new(bytes: &[u8]) -> Option<Self> {
        let length = u32::try_from(bytes.len()).ok()?;
        let data = if bytes.is_empty() { ptr::null() } else { bytes.as_ptr() };
        // SAFETY: The bytes remain live for the call. SHCreateMemStream copies
        // the initial contents and returns a new IStream reference.
        NonNull::new(unsafe { SHCreateMemStream(data, length) }).map(Self)
    }

    fn read(&self) -> Option<Vec<u8>> {
        let stream = self.0.as_ptr();
        let mut length = 0;
        // SAFETY: The stream is live, and the reported size is written to a u64.
        if unsafe { IStream_Size(stream, &mut length) } != 0 || !(1..=MAX_OUTPUT).contains(&length) {
            return None;
        }
        let mut bytes = vec![0; usize::try_from(length).ok()?];
        // SAFETY: The stream is live and the vector has length writable bytes.
        let success = unsafe {
            IStream_Reset(stream) == 0
                && IStream_Read(stream, bytes.as_mut_ptr().cast(), u32::try_from(length).ok()?) == 0
        };
        success.then_some(bytes)
    }
}

// The first three entries of every COM interface are IUnknown.
#[repr(C)]
struct UnknownVtable {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: SHCreateMemStream returns an IStream with a valid IUnknown
        // prefix. We own exactly one reference and release it exactly once.
        unsafe {
            let table = *self.0.as_ptr().cast::<*const UnknownVtable>();
            ((*table).release)(self.0.as_ptr());
        }
    }
}

fn valid_dimensions((width, height): (u32, u32)) -> bool {
    (1..=MAX_EDGE).contains(&width) && (1..=MAX_EDGE).contains(&height)
}

fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if let Some(png) = bytes.strip_prefix(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR") {
        let width = u32::from_be_bytes(png.get(..4)?.try_into().ok()?);
        let height = u32::from_be_bytes(png.get(4..8)?.try_into().ok()?);
        return Some((width, height));
    }
    let mut jpeg = bytes.strip_prefix(b"\xff\xd8")?;
    loop {
        jpeg = jpeg.strip_prefix(b"\xff")?;
        while let Some(rest) = jpeg.strip_prefix(b"\xff") {
            jpeg = rest;
        }
        let (&marker, rest) = jpeg.split_first()?;
        if matches!(marker, 0x00 | 0xd8..=0xda) {
            return None; // Frame metadata must precede start-of-scan or end-of-image.
        }
        let length = usize::from(u16::from_be_bytes(rest.get(..2)?.try_into().ok()?));
        let segment = rest.get(..length)?;
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            let height = u16::from_be_bytes(segment.get(3..5)?.try_into().ok()?);
            let width = u16::from_be_bytes(segment.get(5..7)?.try_into().ok()?);
            return Some((u32::from(width), u32::from(height)));
        }
        if length < 2 {
            return None;
        }
        jpeg = rest.get(length..)?;
    }
}
