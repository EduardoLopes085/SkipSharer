use std::{io, ptr, slice};

use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        BCRYPT_SHA256_ALG_HANDLE, BCryptHash, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
        CryptProtectData, CryptUnprotectData,
    },
};

/// Computes the SHA-256 verifier of a 32-byte pairing token.
/// # Errors
/// Returns an error if Windows CNG cannot hash the token.
pub fn hash_pairing_token(token: &[u8; 32]) -> io::Result<[u8; 32]> {
    let mut verifier = [0; 32];
    // SAFETY: The SHA-256 pseudo-handle is managed by Windows. The input and
    // output have exactly 32 bytes and remain live throughout this call.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            ptr::null(),
            0,
            token.as_ptr(),
            32,
            verifier.as_mut_ptr(),
            32,
        )
    };
    if status < 0 {
        return Err(io::Error::other("Windows could not hash the pairing token"));
    }
    Ok(verifier)
}

/// Seals bytes for the current Windows user through DPAPI.
/// # Errors
/// Returns an error if Windows cannot seal the bytes.
pub fn protect_user_data(bytes: &mut [u8]) -> io::Result<Vec<u8>> {
    transform(bytes, true)
}

/// Unseals bytes protected for the current Windows user through DPAPI.
/// # Errors
/// Returns an error if the sealed bytes are damaged or belong to a different user.
pub fn unprotect_user_data(bytes: &mut [u8]) -> io::Result<Vec<u8>> {
    transform(bytes, false)
}

fn transform(bytes: &mut [u8], seal: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(io::Error::other)?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads only the stated input length, writes the output blob,
    // and accepts null for optional parameters. No machine-wide scope is set.
    let result = unsafe {
        if seal {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    if output.pbData.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "DPAPI returned no data",
        ));
    }
    // SAFETY: On success DPAPI returns an allocation of cbData readable bytes
    // that must be freed by LocalFree after copying it to Rust-managed memory.
    unsafe {
        let data = slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}
