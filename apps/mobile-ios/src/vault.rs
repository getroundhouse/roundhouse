//! Where the phone keeps its key, in the Keychain, and the hub it paired with, in a file beside the app's other data. The
//! phone has one key for every hub, so forgetting a hub doesn't forget it.

use client_dial::PairedHub;
use client_endpoint::ClientKey;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    /// The Keychain refused, while it was `doing` this with the phone's key, such as reading it.
    #[error("couldn't {doing} this phone's key in the Keychain: {source}")]
    Keychain {
        doing: &'static str,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("couldn't {doing} {path}: {source}")]
    File {
        doing: &'static str,
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Encode(#[from] serde_json::Error),
    #[error("the phone's key in the Keychain can't be read: {0}")]
    BadKey(String),
}

/// One hub. Pairing with another replaces it.
pub trait Vault: Send + Sync {
    /// The hub this phone paired with by key, or `None` if it hasn't, or what was kept can't be read.
    fn load(&self) -> Option<PairedHub>;
    fn save(&self, hub: &PairedHub) -> Result<(), VaultError>;
    /// Forgets the hub. What's already gone counts as forgotten. The phone's key stays, since it's the same for every
    /// hub.
    fn forget(&self) -> Result<(), VaultError>;
    /// This phone's key, which every hub knows it by. Made and kept in the Keychain the first time it's asked for.
    fn key(&self) -> Result<ClientKey, VaultError>;
}

#[cfg(any(test, feature = "testing"))]
pub struct MemoryVault {
    hub: parking_lot::Mutex<Option<PairedHub>>,
    key: ClientKey,
    refuses_to_forget: std::sync::atomic::AtomicBool,
}

#[cfg(any(test, feature = "testing"))]
impl Default for MemoryVault {
    fn default() -> Self {
        Self {
            hub: parking_lot::Mutex::default(),
            key: ClientKey::make(),
            refuses_to_forget: std::sync::atomic::AtomicBool::default(),
        }
    }
}

#[cfg(any(test, feature = "testing"))]
impl MemoryVault {
    pub fn refuse_to_forget(&self, refuses: bool) {
        self.refuses_to_forget.store(refuses, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(any(test, feature = "testing"))]
impl Vault for MemoryVault {
    fn load(&self) -> Option<PairedHub> {
        self.hub.lock().clone()
    }

    fn save(&self, hub: &PairedHub) -> Result<(), VaultError> {
        *self.hub.lock() = Some(hub.clone());
        Ok(())
    }

    fn forget(&self) -> Result<(), VaultError> {
        if self.refuses_to_forget.load(std::sync::atomic::Ordering::Relaxed) {
            let source = "the test refused".into();
            return Err(VaultError::Keychain { doing: "remove", source });
        }
        *self.hub.lock() = None;
        Ok(())
    }

    fn key(&self) -> Result<ClientKey, VaultError> {
        Ok(self.key.clone())
    }
}

#[cfg(target_os = "ios")]
pub use device::DeviceVault;

#[cfg(target_os = "ios")]
mod device {
    use std::path::{Path, PathBuf};

    use client_dial::PairedHub;
    use client_endpoint::ClientKey;
    use security_framework::access_control::{ProtectionMode, SecAccessControl};
    use security_framework::passwords::{get_generic_password, set_generic_password_options};
    use security_framework::passwords_options::PasswordOptions;

    use super::{Vault, VaultError};

    /// What the Keychain says when there's no item to read: `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;

    /// Where in the Keychain this phone's key is kept. There's one, whichever hub it's paired with. Keychain items outlive
    /// the app, so a reinstalled app finds the key it had.
    const KEY_SERVICE: &str = "client-key";
    const ACCOUNT: &str = "hub";

    pub struct DeviceVault {
        file: PathBuf,
        /// The key, once read or made, since the Keychain gives it only while the phone is unlocked, and a reconnect
        /// can come while it's locked. Held while it's read or made, so two that ask at once get one.
        key: parking_lot::Mutex<Option<ClientKey>>,
    }

    impl DeviceVault {
        pub fn new(data_dir: &Path) -> DeviceVault {
            DeviceVault { file: data_dir.join("hub.json"), key: parking_lot::Mutex::new(None) }
        }

        fn write(&self, hub: &PairedHub) -> Result<(), VaultError> {
            let failed = |source| VaultError::File { doing: "write", path: self.file.display().to_string(), source };
            if let Some(dir) = self.file.parent() {
                std::fs::create_dir_all(dir).map_err(failed)?;
            }
            std::fs::write(&self.file, serde_json::to_vec(hub)?).map_err(failed)
        }
    }

    fn keychain(doing: &'static str) -> impl Fn(security_framework::base::Error) -> VaultError + Copy {
        move |source| VaultError::Keychain { doing, source: Box::new(source) }
    }

    impl Vault for DeviceVault {
        fn load(&self) -> Option<PairedHub> {
            serde_json::from_slice(&std::fs::read(&self.file).ok()?).ok()
        }

        fn save(&self, hub: &PairedHub) -> Result<(), VaultError> {
            self.write(hub)
        }

        fn forget(&self) -> Result<(), VaultError> {
            match std::fs::remove_file(&self.file) {
                Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
                    Err(VaultError::File { doing: "remove", path: self.file.display().to_string(), source })
                }
                Ok(()) | Err(_) => Ok(()),
            }
        }

        fn key(&self) -> Result<ClientKey, VaultError> {
            let mut kept = self.key.lock();
            if let Some(key) = &*kept {
                return Ok(key.clone());
            }
            let key = read_or_make()?;
            *kept = Some(key.clone());
            Ok(key)
        }
    }

    fn read_or_make() -> Result<ClientKey, VaultError> {
        match get_generic_password(KEY_SERVICE, ACCOUNT) {
            Ok(text) => {
                let text = String::from_utf8(text).map_err(|e| VaultError::BadKey(e.to_string()))?;
                ClientKey::from_text(&text).map_err(|e| VaultError::BadKey(e.to_string()))
            }
            Err(e) if e.code() == NOT_FOUND => {
                let key = ClientKey::make();
                // The key is this phone's alone, so it stays out of backups that could restore it onto another.
                let access = SecAccessControl::create_with_protection(
                    Some(ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly),
                    0,
                )
                .map_err(keychain("save"))?;
                let mut options = PasswordOptions::new_generic_password(KEY_SERVICE, ACCOUNT);
                options.set_access_control(access);
                set_generic_password_options(key.to_text().as_bytes(), options).map_err(keychain("save"))?;
                Ok(key)
            }
            Err(e) => Err(keychain("read")(e)),
        }
    }
}
