//! This device's own key, which every hub knows it by, kept only in the system's credential store: the Keychain on a
//! Mac or a phone, Credential Manager on Windows, and the Secret Service on Linux. A key is made only once the store
//! has said, without an error, that it holds none, so a store that's locked, refuses or isn't running never gives the
//! device another identity.

mod kept;
mod store;
mod system;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use client_endpoint::ClientKey;
pub use kept::KeyError;
use parking_lot::Mutex;
pub use store::{Store, StoreError};
use system::DiscoveryStore;

type Open = Box<dyn Fn() -> Result<Box<dyn Store>, StoreError> + Send + Sync>;

/// This device's key, which the store gives once, and the app uses for as long as it runs.
pub struct DeviceKey {
    /// Opens the store anew for each try, so one that failed is asked again on the next.
    open: Open,
    lock: PathBuf,
    /// Held while the store is asked, so two that ask at once ask it once and agree on the key.
    key: Mutex<Option<ClientKey>>,
}

impl DeviceKey {
    /// The key the system's store keeps under `service` and `account`. `lock`, beside the app's other data, is held
    /// while a key is moved or made, so copies of the app that start together agree on one.
    pub fn in_the_system_store(service: String, account: &'static str, lock: PathBuf) -> Self {
        Self::new(move || open_the_system_store(&service, account), lock)
    }

    /// The key in the store `open` opens, such as one that also moves it from where an earlier build kept it.
    pub fn new(open: impl Fn() -> Result<Box<dyn Store>, StoreError> + Send + Sync + 'static, lock: PathBuf) -> Self {
        Self { open: Box::new(open), lock, key: Mutex::new(None) }
    }

    /// Blocks while the store answers, such as while it asks the person to unlock it, so it's never called on a UI
    /// thread. An error is for a person to fix, and the next call asks the store again.
    pub fn key(&self) -> Result<ClientKey, KeyError> {
        let mut key = self.key.lock();
        if let Some(key) = &*key {
            return Ok(key.clone());
        }
        let read = (self.open)().map_err(KeyError::from).and_then(|store| kept::read_or_make(&*store, &self.lock));
        match read {
            Ok(read) => {
                let keys = std::sync::Arc::new(DiscoveryStore::for_client(&read));
                let read = read.with_discovery_keys(keys);
                *key = Some(read.clone());
                Ok(read)
            }
            Err(e) => {
                tracing::error!(
                    name: "client_key.unavailable",
                    error = %e,
                    "Couldn't have this device's key, so it connects to no hub until it's asked again"
                );
                Err(e)
            }
        }
    }
}

/// The system's store at the key's entry under `service` and `account`, for an app's store that wraps it and adds to
/// it, such as where an earlier build kept the key.
pub fn open_the_system_store(service: &str, account: &str) -> Result<Box<dyn Store>, StoreError> {
    Ok(Box::new(system::System::open(service, account)?))
}
