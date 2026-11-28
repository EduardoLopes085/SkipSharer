//! Windows handle operations that are unavailable in the standard library.

#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

mod credentials;
mod thumbnails;

pub use credentials::{hash_pairing_token, protect_user_data, unprotect_user_data};
pub use thumbnails::{MAX_THUMBNAIL_INPUT, thumbnail_png};

use std::{
    ffi::OsString, fs::File, io, os::windows::ffi::OsStringExt, os::windows::io::AsRawHandle,
    path::PathBuf,
};

use windows_sys::Win32::Storage::FileSystem::{
    FILE_TYPE_DISK, GetFileType, GetFinalPathNameByHandleW, VOLUME_NAME_DOS,
};

/// Resolves a disk file's final Windows path from its existing handle.
///
/// # Errors
///
/// Returns an error for non-disk handles or when Windows cannot resolve the path.
pub fn final_disk_path(file: &File) -> io::Result<PathBuf> {
    let handle = file.as_raw_handle();
    // SAFETY: The borrowed File owns a live handle for the duration of the call.
    if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a disk handle",
        ));
    }

    let mut buffer = vec![0_u16; 512];
    loop {
        let capacity = u32::try_from(buffer.len()).map_err(io::Error::other)?;
        // SAFETY: The file owns a live handle and buffer has capacity writable u16 values.
        let written = unsafe {
            GetFinalPathNameByHandleW(handle, buffer.as_mut_ptr(), capacity, VOLUME_NAME_DOS)
        };
        if written == 0 {
            return Err(io::Error::last_os_error());
        }
        let written = usize::try_from(written).map_err(io::Error::other)?;
        if written < buffer.len() {
            buffer.truncate(written);
            return Ok(PathBuf::from(OsString::from_wide(&buffer)));
        }
        if written <= buffer.len() || written > 32_768 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid Windows path length",
            ));
        }
        buffer.resize(written, 0);
    }
}
