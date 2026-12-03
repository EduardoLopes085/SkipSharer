use std::{
    io,
    net::{IpAddr, SocketAddr},
    num::NonZeroU16,
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{lan::can_bind, state_file};

/// The preferred LAN address and port. An absent IP selects an adapter automatically.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkConfig {
    /// Fixed private address, or automatic adapter selection.
    pub ip: Option<IpAddr>,
    /// Preferred port before any fallback.
    pub port: NonZeroU16,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            ip: None,
            port: NonZeroU16::new(8787).unwrap_or(NonZeroU16::MIN),
        }
    }
}

impl NetworkConfig {
    /// Loads the profile's LAN preferences, using defaults for a new profile.
    /// # Errors
    /// Returns an error if the file is invalid or inaccessible.
    pub fn load(path: &Path) -> io::Result<Self> {
        match state_file::read(path, 1024)? {
            Some(bytes) => serde_json::from_slice::<Self>(&bytes)?.validate(),
            None => Ok(Self::default()),
        }
    }

    /// Saves validated preferences atomically.
    /// # Errors
    /// Returns an error for an invalid address or failed write.
    pub fn save(self, path: &Path) -> io::Result<()> {
        self.validate()?;
        state_file::replace(path, &state_file::json_bytes(self, 1024)?)
    }

    fn validate(self) -> io::Result<Self> {
        if self
            .ip
            .is_some_and(|ip| !can_bind(SocketAddr::new(ip, self.port.get())))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "address outside LAN policy",
            ));
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_restore_without_accepting_zero_or_public_addresses() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("network.json");
        assert_eq!(NetworkConfig::load(&path)?, NetworkConfig::default());
        let settings = NetworkConfig {
            ip: Some([192, 168, 1, 20].into()),
            port: NonZeroU16::MIN,
        };
        settings.save(&path)?;
        assert_eq!(NetworkConfig::load(&path)?, settings);
        std::fs::write(&path, br#"{"ip":"0.0.0.0","port":8787}"#)?;
        assert!(NetworkConfig::load(&path).is_err());
        std::fs::write(&path, br#"{"ip":null,"port":0}"#)?;
        assert!(NetworkConfig::load(&path).is_err());
        Ok(())
    }
}
