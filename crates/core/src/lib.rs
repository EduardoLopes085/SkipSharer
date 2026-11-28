//! Core domain logic for SkipSharer.

#![forbid(unsafe_code)]

pub mod paths;

/// Safe platform services provided by Windows.
#[cfg(windows)]
pub mod windows {
    pub use skipsharer_windows_file::{
        MAX_THUMBNAIL_INPUT, hash_pairing_token, protect_user_data, thumbnail_png, unprotect_user_data,
    };
}

/// The last known availability of an item in the library.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShareStatus {
    /// The item's last validation succeeded.
    Active,
    /// The item was absent or invalid when last checked.
    Missing,
}

impl ShareStatus {
    /// Reports whether the item's status allows it to appear in the mobile list.
    ///
    /// Callers must apply the other listing rules and revalidate the file on access.
    pub fn is_eligible_for_listing(self) -> bool {
        matches!(self, Self::Active)
    }
}

#[cfg(test)]
mod tests {
    use super::ShareStatus;

    #[test]
    fn active_item_passes_the_listing_status_filter() {
        assert!(ShareStatus::Active.is_eligible_for_listing());
    }

    #[test]
    fn missing_item_is_excluded_from_the_listing() {
        assert!(!ShareStatus::Missing.is_eligible_for_listing());
    }
}
