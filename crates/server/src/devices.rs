use std::{
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use sha2::{Digest, Sha256};
use skipsharer_core::windows::{protect_user_data, unprotect_user_data};
use subtle::{Choice, ConstantTimeEq};

use crate::{
    sessions::{encode, random_token},
    state_file,
};

pub(crate) const SESSION_TTL: Duration = Duration::from_secs(365 * 24 * 60 * 60);
const MAX_DEVICES: usize = 32;
const MAX_BYTES: usize = 8 * 1024;
const LEGACY_MAGIC: &[u8] = b"SkipSharer paired devices v1\0";
const MAGIC: &[u8] = b"SkipSharer paired devices v2\0";
const RECORD_LENGTH: usize = 40;

#[derive(Clone)]
struct Device {
    verifier: [u8; 32],
    expires: u64,
}

#[derive(Default)]
struct Registry {
    secure: bool,
    entries: Vec<Device>,
}

/// Safe, local metadata for a paired browser.
#[derive(Serialize)]
pub struct DeviceSummary {
    /// Stable management identifier, separate from the credential.
    pub id: String,
    /// Expiration as Unix seconds.
    pub expires_at: u64,
}

impl Device {
    fn id(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"SkipSharer local device ID");
        hash.update(self.verifier);
        encode(&hash.finalize().into())
    }
}

/// Device authorizations. In production the database is protected by Windows DPAPI.
#[derive(Clone, Default)]
pub struct Devices {
    registry: Arc<Mutex<Registry>>,
    path: Option<Arc<PathBuf>>,
}

impl Devices {
    /// Loads the protected authorizations for the current Windows user.
    /// # Errors
    /// Returns an error if the existing database cannot be read or authenticated.
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let entries = match state_file::read(&path, MAX_BYTES)? {
            Some(mut sealed) => {
                let bytes = unprotect_user_data(&mut sealed)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                deserialize(&bytes)?
            }
            None => Registry::default(),
        };
        Ok(Self {
            registry: Arc::new(Mutex::new(entries)),
            path: Some(Arc::new(path)),
        })
    }

    /// Preserves an invalid database under a new name and starts with no authorizations.
    /// # Errors
    /// Returns ordinary I/O errors and refuses recovery if the old data cannot be preserved.
    pub fn load_recovering(path: PathBuf) -> io::Result<(Self, bool)> {
        match Self::load(path.clone()) {
            Ok(devices) => Ok((devices, false)),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                state_file::preserve_invalid(&path, "devices-invalid-")?;
                Ok((Self::load(path)?, true))
            }
            Err(error) => Err(error),
        }
    }

    /// Lists the active authorizations for local administration.
    /// # Errors
    /// Returns an error if the registry or system clock is unavailable.
    pub fn list(&self) -> io::Result<Vec<DeviceSummary>> {
        let now = seconds_now().ok_or_else(|| io::Error::other("invalid clock"))?;
        let registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?;
        Ok(registry
            .entries
            .iter()
            .filter(|entry| entry.expires > now)
            .map(|entry| DeviceSummary {
                id: entry.id(),
                expires_at: entry.expires,
            })
            .collect())
    }

    /// Removes one authorization by its management ID.
    /// # Errors
    /// Returns an error if the updated registry cannot be persisted.
    pub fn revoke_one(&self, id: &str) -> io::Result<bool> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?;
        let Some(index) = registry.entries.iter().position(|entry| entry.id() == id) else {
            return Ok(false);
        };
        let mut next = registry.entries.clone();
        next.remove(index);
        self.write(registry.secure, &next)?;
        registry.entries = next;
        Ok(true)
    }

    pub(crate) fn activate_transport(&self, secure: bool) -> io::Result<()> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?;
        if registry.secure != secure {
            self.write(secure, &[])?;
            registry.entries.clear();
            registry.secure = secure;
        }
        Ok(())
    }

    pub(crate) fn issue(&self, secure: bool) -> Option<[u8; 32]> {
        let now = seconds_now()?;
        let mut registry = self.registry.lock().ok()?;
        if registry.secure != secure {
            return None;
        }
        let mut next: Vec<_> = registry
            .entries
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
        self.write(secure, &next).ok()?;
        registry.entries = next;
        Some(token)
    }

    pub(crate) fn authorizes(&self, token: &[u8; 32], secure: bool) -> bool {
        let (Some(now), Ok(registry)) = (seconds_now(), self.registry.lock()) else {
            return false;
        };
        let verifier: [u8; 32] = Sha256::digest(token).into();
        if registry.secure != secure {
            return false;
        }
        bool::from(
            registry
                .entries
                .iter()
                .fold(Choice::from(0), |valid, device| {
                    valid
                        | (device.verifier.ct_eq(&verifier)
                            & Choice::from(u8::from(device.expires > now)))
                }),
        )
    }

    /// Clears all paired browsers.
    /// # Errors
    /// Returns an error if the updated registry cannot be persisted.
    pub fn revoke_all(&self) -> io::Result<()> {
        let mut registry = self
            .registry
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?;
        self.write(registry.secure, &[])?;
        registry.entries.clear();
        Ok(())
    }

    fn write(&self, secure: bool, entries: &[Device]) -> io::Result<()> {
        if let Some(path) = &self.path {
            save(path, secure, entries)?;
        }
        Ok(())
    }
}

fn seconds_now() -> Option<u64> {
    Some(SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs())
}

fn save(path: &Path, secure: bool, entries: &[Device]) -> io::Result<()> {
    let mut bytes = MAGIC.to_vec();
    bytes.push(u8::from(secure));
    for device in entries {
        bytes.extend_from_slice(&device.verifier);
        bytes.extend_from_slice(&device.expires.to_le_bytes());
    }
    state_file::replace(path, &protect_user_data(&mut bytes)?)
}

fn deserialize(bytes: &[u8]) -> io::Result<Registry> {
    let mode = bytes
        .strip_prefix(LEGACY_MAGIC)
        .map(|data| (false, data))
        .or_else(|| match bytes.strip_prefix(MAGIC)?.split_first()? {
            (0, data) => Some((false, data)),
            (1, data) => Some((true, data)),
            _ => None,
        });
    let (secure, data) = mode
        .filter(|(_, data)| {
            data.len().is_multiple_of(RECORD_LENGTH) && data.len() / RECORD_LENGTH <= MAX_DEVICES
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid device database"))?;
    let entries = data
        .as_chunks::<RECORD_LENGTH>()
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
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid device record"))?;
    Ok(Registry { secure, entries })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrading_retires_legacy_http_credentials_and_keeps_new_tls_sessions() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("devices.dat");
        let old = [9; 32];
        let mut legacy = LEGACY_MAGIC.to_vec();
        legacy.extend_from_slice(&Sha256::digest(old));
        legacy.extend_from_slice(&u64::MAX.to_le_bytes());
        state_file::replace(&path, &protect_user_data(&mut legacy)?)?;
        let devices = Devices::load(path.clone())?;
        assert!(devices.authorizes(&old, false));
        devices.activate_transport(true)?;
        assert!(!devices.authorizes(&old, false));
        assert!(!devices.authorizes(&old, true));
        assert!(devices.issue(false).is_none());
        let secure = devices
            .issue(true)
            .ok_or_else(|| io::Error::other("token unavailable"))?;
        let devices = Devices::load(path.clone())?;
        devices.activate_transport(true)?;
        assert!(devices.authorizes(&secure, true));
        assert!(!devices.authorizes(&secure, false));
        devices.activate_transport(false)?;
        assert!(!Devices::load(path)?.authorizes(&secure, true));
        Ok(())
    }

    #[test]
    fn protected_database_survives_restart_and_revocation() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("devices.dat");
        let store = Devices::load(path.clone())?;
        let token = store
            .issue(false)
            .ok_or_else(|| io::Error::other("token unavailable"))?;
        let mut altered = token;
        if let Some(first) = altered.first_mut() {
            *first ^= 1;
        }
        let restored = Devices::load(path.clone())?;
        assert!(restored.authorizes(&token, false));
        assert!(!restored.authorizes(&altered, false));
        let original = std::fs::read(&path)?;
        assert!(!original.windows(token.len()).any(|bytes| bytes == token));
        restored.revoke_all()?;
        assert!(!Devices::load(path.clone())?.authorizes(&token, false));
        let mut corrupt = original;
        if let Some(byte) = corrupt.last_mut() {
            *byte ^= 1;
        }
        std::fs::write(&path, &corrupt)?;
        assert!(Devices::load(path.clone()).is_err());
        let (recovered, changed) = Devices::load_recovering(path.clone())?;
        assert!(changed);
        assert!(!recovered.authorizes(&token, false));
        let saved = std::fs::read_dir(directory.path())?.collect::<io::Result<Vec<_>>>()?;
        let [backup] = saved.as_slice() else {
            return Err(io::Error::other("missing preserved data"));
        };
        assert_eq!(std::fs::read(backup.path())?, corrupt);
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn revoking_one_browser_preserves_the_other_after_restart() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("devices.dat");
        let store = Devices::load(path.clone())?;
        let first = store
            .issue(false)
            .ok_or_else(|| io::Error::other("token unavailable"))?;
        let second = store
            .issue(false)
            .ok_or_else(|| io::Error::other("token unavailable"))?;
        let entries = store.list()?;
        let [first_browser, _] = entries.as_slice() else {
            return Err(io::Error::other("missing browsers"));
        };
        assert!(store.revoke_one(&first_browser.id)?);
        let restored = Devices::load(path)?;
        assert!(!restored.authorizes(&first, false));
        assert!(restored.authorizes(&second, false));
        Ok(())
    }

    #[test]
    fn expired_device_is_denied() -> io::Result<()> {
        let store = Devices::default();
        let token = [7; 32];
        store
            .registry
            .lock()
            .map_err(|_| io::Error::other("device database unavailable"))?
            .entries
            .push(Device {
                verifier: Sha256::digest(token).into(),
                expires: 0,
            });
        assert!(!store.authorizes(&token, false));
        Ok(())
    }
}
