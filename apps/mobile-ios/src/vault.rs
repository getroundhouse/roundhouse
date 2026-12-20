//! Where the phone keeps its key, in the Keychain, and the hubs it paired with, in a file beside the app's other data.
//! The phone has one key for every hub, so forgetting a hub doesn't forget it.

use client_endpoint::ClientKey;

use crate::paired_hubs::PairedHubs;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error(transparent)]
    Key(#[from] device_key::KeyError),
    #[error(transparent)]
    Discovery(#[from] client_endpoint::DiscoveryUnavailable),
    #[error("couldn't {doing} {path}: {source}")]
    File {
        doing: &'static str,
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub trait Vault: Send + Sync {
    fn save(&self, hubs: &PairedHubs) -> Result<(), VaultError>;
    /// This phone's key, which every hub knows it by. Made and kept in the Keychain the first time it's asked for.
    fn key(&self) -> Result<ClientKey, VaultError>;
}

#[cfg(any(test, feature = "testing"))]
pub struct MemoryVault {
    hubs: parking_lot::Mutex<PairedHubs>,
    key: ClientKey,
    refuses_to_save: std::sync::atomic::AtomicBool,
}

#[cfg(any(test, feature = "testing"))]
impl Default for MemoryVault {
    fn default() -> Self {
        Self {
            hubs: parking_lot::Mutex::default(),
            key: ClientKey::make(),
            refuses_to_save: std::sync::atomic::AtomicBool::default(),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl MemoryVault {
    pub fn refuse_to_save(&self, refuses: bool) {
        self.refuses_to_save.store(refuses, std::sync::atomic::Ordering::Relaxed);
    }

    /// Keeps `hub` beside those kept already, and shows it.
    pub fn keep(&self, hub: client_dial::PairedHub) {
        self.hubs.lock().keep(hub);
    }

    pub fn load(&self) -> PairedHubs {
        self.hubs.lock().clone()
    }
}

#[cfg(any(test, feature = "testing"))]
impl Vault for MemoryVault {
    fn save(&self, hubs: &PairedHubs) -> Result<(), VaultError> {
        if self.refuses_to_save.load(std::sync::atomic::Ordering::Relaxed) {
            let source = std::io::Error::other("the test refused");
            return Err(VaultError::File { doing: "write", path: "memory".to_string(), source });
        }
        *self.hubs.lock() = hubs.clone();
        Ok(())
    }

    fn key(&self) -> Result<ClientKey, VaultError> {
        Ok(self.key.clone())
    }
}

#[cfg(any(target_os = "ios", test))]
pub use device::DeviceVault;

#[cfg(any(target_os = "ios", test))]
mod device {
    use std::path::{Path, PathBuf};

    use client_endpoint::ClientKey;
    use device_key::DeviceKey;

    use super::{Vault, VaultError};
    use crate::paired_hubs::PairedHubs;

    /// Where in the Keychain this phone's key is kept. There's one, whichever hub it's paired with. Keychain items
    /// outlive the app, so a reinstalled app finds the key it had.
    const KEY_SERVICE: &str = "client-key";
    const ACCOUNT: &str = "hub";

    pub struct DeviceVault {
        file: PathBuf,
        /// Kept once read or made, since the Keychain gives it only while the phone is unlocked, and a reconnect can
        /// come while it's locked.
        key: DeviceKey,
    }

    impl DeviceVault {
        pub fn new(data_dir: &Path) -> DeviceVault {
            let key =
                DeviceKey::in_the_system_store(KEY_SERVICE.to_string(), ACCOUNT, data_dir.join("client-key.lock"));
            DeviceVault { file: data_dir.join("hubs.json"), key }
        }

        pub fn load(&self) -> Result<PairedHubs, VaultError> {
            match std::fs::read(&self.file) {
                Ok(kept) => Ok(serde_json::from_slice(&kept)?),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(PairedHubs::default()),
                Err(source) => Err(VaultError::File { doing: "read", path: self.file.display().to_string(), source }),
            }
        }
    }

    impl Vault for DeviceVault {
        fn save(&self, hubs: &PairedHubs) -> Result<(), VaultError> {
            let failed = |source| VaultError::File { doing: "write", path: self.file.display().to_string(), source };
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir).map_err(failed)?;
            }
            // A failed update to a hub's capabilities must leave the saved pairings intact.
            let partial = self.file.with_extension("partial");
            std::fs::write(&partial, serde_json::to_vec(hubs)?).map_err(failed)?;
            std::fs::rename(partial, &self.file).map_err(failed)
        }

        fn key(&self) -> Result<ClientKey, VaultError> {
            Ok(self.key.key()?)
        }
    }
}
