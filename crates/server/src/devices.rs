use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};
use skipsharer_core::windows::{protect_user_data, unprotect_user_data};
use subtle::{Choice, ConstantTimeEq};

use crate::{sessions::random_token, state_file};

pub(crate) const SESSION_TTL: Duration = Duration::from_secs(365 * 24 * 60 * 60);
const MAX_DEVICES: usize = 32;
const MAX_BYTES: usize = 8 * 1024;
const MAGIC: &[u8] = b"SkipSharer paired devices v1\0";
const RECORD_LENGTH: usize = 40;

#[derive(Clone)]
struct Device {
    verifier: [u8; 32],
    expires: u64,
}

/// Device authorizations. In production the database is protected by Windows DPAPI.
#[derive(Clone, Default)]
pub struct Devices {
    entries: Arc<Mutex<Vec<Device>>>,
    path: Option<Arc<PathBuf>>,
}

impl Devices {
    /// Loads the protected authorizations for the current Windows user.
    /// # Errors
    /// Returns an error if the existing database cannot be read or authenticated.
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let entries = match state_file::read(&path, MAX_BYTES)? {
            Some(mut sealed) => deserialize(&unprotect_user_data(&mut sealed)?)?,
            None => Vec::new(),
        };
        Ok(Self {
            entries: Arc::new(Mutex::new(entries)),
            path: Some(Arc::new(path)),
        })
    }

    pub(crate) fn issue(&self) -> Option<[u8; 32]> {
        let now = seconds_now()?;
        let mut entries = self.entries.lock().ok()?;
        let mut next: Vec<_> = entries
            .iter()
            .filter(|device| device.expires > now)
            .cloned()
            .collect();
        if next.len() >= MAX_DEVICES {
            return None;
        }
        let token = random_token()?;
        next.push(Device {
            verifier: Sha256::digest(token).into(),
            expires: now.checked_add(SESSION_TTL.as_secs())?,
        });
        self.write(&next).ok()?;
        *entries = next;
        Some(token)
    }

    pub(crate) fn authorizes(&self, token: &[u8; 32]) -> bool {
        let (Some(now), Ok(entries)) = (seconds_now(), self.entries.lock()) else {
            return false;
        };
        let verifier: [u8; 32] = Sha256::digest(token).into();
        bool::from(entries.iter().fold(Choice::from(0), |valid, device| {
            valid
                | (device.verifier.ct_eq(&verifier) & Choice::from(u8::from(device.expires > now)))
        }))
    }

    pub(crate) fn revoke(&self) -> io::Result<()> {
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?;
        self.write(&[])?;
        entries.clear();
        Ok(())
    }

    fn write(&self, entries: &[Device]) -> io::Result<()> {
        if let Some(path) = &self.path {
            save(path, entries)?;
        }
        Ok(())
    }
}

fn seconds_now() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn save(path: &Path, entries: &[Device]) -> io::Result<()> {
    let mut bytes = MAGIC.to_vec();
    for device in entries {
        bytes.extend_from_slice(&device.verifier);
        bytes.extend_from_slice(&device.expires.to_le_bytes());
    }
    state_file::replace(path, &protect_user_data(&mut bytes)?)
}

fn deserialize(bytes: &[u8]) -> io::Result<Vec<Device>> {
    let data = bytes
        .strip_prefix(MAGIC)
        .filter(|data| {
            data.len().is_multiple_of(RECORD_LENGTH) && data.len() / RECORD_LENGTH <= MAX_DEVICES
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid device database"))?;
    data.as_chunks::<RECORD_LENGTH>()
        .0
        .iter()
        .map(|record| {
            let (verifier, expiry) = record.split_at_checked(32)?;
            Some(Device {
                verifier: verifier.try_into().ok()?,
                expires: u64::from_le_bytes(expiry.try_into().ok()?),
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid device record"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_database_survives_restart_and_revocation() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("devices.dat");
        let store = Devices::load(path.clone())?;
        let token = store
            .issue()
            .ok_or_else(|| io::Error::other("token unavailable"))?;
        let mut altered = token;
        if let Some(first) = altered.first_mut() {
            *first ^= 1;
        }
        let restored = Devices::load(path.clone())?;
        assert!(restored.authorizes(&token));
        assert!(!restored.authorizes(&altered));
        let original = std::fs::read(&path)?;
        assert!(!original.windows(token.len()).any(|bytes| bytes == token));
        restored.revoke()?;
        assert!(!Devices::load(path.clone())?.authorizes(&token));
        let mut corrupt = original;
        if let Some(byte) = corrupt.last_mut() {
            *byte ^= 1;
        }
        std::fs::write(&path, corrupt)?;
        assert!(Devices::load(path.clone()).is_err());
        Ok(())
    }

    #[test]
    fn expired_device_is_denied() -> io::Result<()> {
        let store = Devices::default();
        let token = [7; 32];
        store
            .entries
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?
            .push(Device {
                verifier: Sha256::digest(token).into(),
                expires: 0,
            });
        assert!(!store.authorizes(&token));
        Ok(())
    }
}
