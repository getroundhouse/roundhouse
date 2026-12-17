//! The system's store, opened at the key's entry, which each platform's module finds.

use client_endpoint::{ClientKey, DiscoveryKey, DiscoveryKeys, DiscoveryUnavailable};
use keyring_core::Entry;
use protocol::model::HubKey;

use super::platform;
use crate::KeyError;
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

pub(crate) struct DiscoveryStore(String);

impl DiscoveryStore {
    pub(crate) fn for_client(client: &ClientKey) -> Self {
        Self(client.public())
    }

    fn entry(&self, hub: &HubKey) -> Result<Credential, KeyError> {
        Ok(Credential(System::open(&service(&self.0, hub), "discovery")?))
    }
}

impl DiscoveryKeys for DiscoveryStore {
    fn read(&self, hub: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
        self.entry(hub).and_then(|entry| entry.read()).map_err(|e| DiscoveryUnavailable(e.into()))
    }

    fn set(&self, hub: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        self.entry(hub).and_then(|entry| entry.set(key)).map_err(|e| DiscoveryUnavailable(e.into()))
    }
}

struct Credential(System);

impl Credential {
    fn read(&self) -> Result<Option<DiscoveryKey>, KeyError> {
        let Some(bytes) = self.0.read()? else { return Ok(None) };
        let Ok(key) = bytes.try_into() else {
            tracing::warn!(name: "discovery.invalid_key", "Ignoring a malformed discovery key");
            return Ok(None);
        };
        Ok(Some(DiscoveryKey::from_bytes(key)))
    }

    fn set(&self, key: Option<&DiscoveryKey>) -> Result<(), KeyError> {
        if let Some(key) = key {
            self.0.write(key.as_bytes())?;
            if self.0.read()?.as_deref() != Some(key.as_bytes()) {
                return Err(KeyError::NotKept);
            }
        } else {
            self.0.delete()?;
        }
        Ok(())
    }
}

// Credential Manager identifies an entry by service alone, even when the accounts differ.
fn service(client: &str, hub: &HubKey) -> String {
    format!("roundhouse-discovery-v1-{client}-{hub}")
}

impl System {
    fn delete(&self) -> Result<(), StoreError> {
        match self.0.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use keyring_core::api::CredentialStoreApi as _;

    use super::*;

    #[test]
    fn forgetting_one_pairing_leaves_the_others_discoverable() {
        let store = keyring_core::mock::Store::new().unwrap();
        let open = |client: &ClientKey, hub: &HubKey| {
            Credential(System(store.build(&service(&client.public(), hub), "discovery", None).unwrap()))
        };
        let phone = ClientKey::make();
        let home = HubKey::from("home");
        let first = open(&phone, &home);
        let others = [open(&phone, &HubKey::from("work")), open(&ClientKey::make(), &home)];
        assert!(first.read().unwrap().is_none());
        first.set(Some(&DiscoveryKey::from_bytes([1; 32]))).unwrap();
        for other in &others {
            assert!(other.read().unwrap().is_none());
            other.set(Some(&DiscoveryKey::from_bytes([2; 32]))).unwrap();
        }

        open(&phone, &home).set(None).unwrap();
        first.set(None).unwrap();

        assert!(first.read().unwrap().is_none());
        for other in &others {
            assert_eq!(other.read().unwrap().unwrap().as_bytes(), &[2; 32]);
        }
    }
}
