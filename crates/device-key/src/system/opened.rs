//! The system's store, opened at the key's entry, which each platform's module finds.

use keyring_core::Entry;

use super::platform;
use crate::store::{Store, StoreError};

pub(crate) struct System(Entry);

impl System {
    pub(crate) fn open(service: &str, account: &str) -> Result<Self, StoreError> {
        Ok(Self(platform::entry(service, account)?))
    }
}

impl Store for System {
    fn read(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.0.get_secret().map(Some).or_else(StoreError::or_absent)
    }

    fn write(&self, key: &[u8]) -> Result<(), StoreError> {
        Ok(self.0.set_secret(key)?)
    }
}
