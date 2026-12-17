//! A phone captures a pairing before handing work to a background thread. Forget retires it
//! without waiting for a credential prompt. Only operations on the same hub share a lock.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use parking_lot::Mutex;
use protocol::model::HubKey;

use crate::{DiscoveryKey, DiscoveryKeys, DiscoveryUnavailable};

#[derive(Default)]
pub struct Pairings(Mutex<HashMap<HubKey, Weak<Entry>>>);

#[derive(Default)]
struct Entry {
    generation: AtomicU64,
    writing: Mutex<()>,
}

#[derive(Clone)]
pub struct Pairing {
    hub: HubKey,
    entry: Arc<Entry>,
    generation: u64,
}

impl Pairings {
    /// Once all links and pending operations are gone, there is no older work to guard against.
    pub fn current(&self, hub: &HubKey) -> Pairing {
        let mut entries = self.0.lock();
        let entry = entries.get(hub).and_then(Weak::upgrade).unwrap_or_else(|| {
            entries.retain(|_, entry| entry.strong_count() > 0);
            let entry = Arc::new(Entry::default());
            entries.insert(hub.clone(), Arc::downgrade(&entry));
            entry
        });
        let generation = entry.generation.load(Ordering::Acquire);
        Pairing { hub: hub.clone(), entry, generation }
    }

    /// Call after saving the hub list. The returned deletion can run later, even after another pairing.
    #[must_use]
    pub fn forget(&self, hub: &HubKey) -> Pairing {
        let mut pairing = self.current(hub);
        pairing.generation = pairing.entry.generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        pairing
    }
}

impl Pairing {
    pub fn hub(&self) -> &HubKey {
        &self.hub
    }

    pub fn is_current(&self) -> bool {
        self.entry.generation.load(Ordering::Acquire) == self.generation
    }

    /// Both the check and the store operation must be ordered with respect to other writers.
    /// A write already inside the store when Forget runs finishes before its cleanup can start.
    pub fn update(&self, store: &dyn DiscoveryKeys, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
        let _writing = self.entry.writing.lock();
        if self.is_current() {
            store.set(&self.hub, key)?;
        }
        Ok(())
    }

    /// A failed pairing must leave the old link usable. Advance only after the new key is safe.
    /// Returns false when the operation lost its place to Forget or another pairing.
    pub fn replace(&self, store: &dyn DiscoveryKeys, key: Option<&DiscoveryKey>) -> Result<bool, DiscoveryUnavailable> {
        let _writing = self.entry.writing.lock();
        if !self.is_current() {
            return Ok(false);
        }
        store.set(&self.hub, key)?;
        // Forget can retire us during the write. Its deletion must still be current.
        Ok(self
            .entry
            .generation
            .compare_exchange(self.generation, self.generation.wrapping_add(1), Ordering::AcqRel, Ordering::Acquire)
            .is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClientKey;

    #[derive(Default)]
    struct Store(Mutex<Option<DiscoveryKey>>);

    impl DiscoveryKeys for Store {
        fn read(&self, _: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
            Ok(self.0.lock().clone())
        }

        fn set(&self, _: &HubKey, key: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
            *self.0.lock() = key.cloned();
            Ok(())
        }
    }

    #[test]
    fn a_reconnect_cannot_restore_a_forgotten_credential() {
        let hub = HubKey::from("home");
        let pairings = Pairings::default();
        let store = Store::default();
        let key = DiscoveryKey::from_bytes([1; 32]);
        let old = pairings.current(&hub);
        old.update(&store, Some(&key)).unwrap();
        pairings.forget(&hub).update(&store, None).unwrap();
        old.update(&store, Some(&key)).unwrap();
        assert!(store.read(&hub).unwrap().is_none());
    }

    #[test]
    fn a_new_pairing_supersedes_dials_from_another_copy_of_the_device_key() {
        let hub = HubKey::from("home");
        let store = Arc::new(Store::default());
        let device = ClientKey::make().with_discovery_keys(store.clone());
        let reconnect = device.clone().pairing(&hub).unwrap();
        let new = DiscoveryKey::from_bytes([2; 32]);
        assert!(device.pairing(&hub).unwrap().replace(&*store, Some(&new)).unwrap());
        reconnect.update(&*store, Some(&DiscoveryKey::from_bytes([1; 32]))).unwrap();
        assert!(store.read(&hub).unwrap().unwrap().as_bytes().eq(new.as_bytes()));
    }

    #[test]
    fn forgetting_during_a_write_retires_it_without_waiting_for_the_store() {
        struct DuringWrite<'a> {
            pairings: &'a Pairings,
            deletion: Mutex<Option<Pairing>>,
        }

        impl DiscoveryKeys for DuringWrite<'_> {
            fn read(&self, _: &HubKey) -> Result<Option<DiscoveryKey>, DiscoveryUnavailable> {
                unreachable!()
            }

            fn set(&self, hub: &HubKey, _: Option<&DiscoveryKey>) -> Result<(), DiscoveryUnavailable> {
                let deletion = self.pairings.forget(hub);
                assert!(deletion.entry.writing.try_lock().is_none());
                *self.deletion.lock() = Some(deletion);
                Ok(())
            }
        }

        let pairings = Pairings::default();
        let pending = pairings.current(&"home".into());
        let other = pairings.current(&"office".into());
        let blocked = DuringWrite { pairings: &pairings, deletion: Mutex::new(None) };
        assert!(!pending.replace(&blocked, Some(&DiscoveryKey::from_bytes([1; 32]))).unwrap());
        let deletion = blocked.deletion.into_inner().unwrap();
        assert!(deletion.is_current());
        assert!(!pending.is_current());
        assert!(other.is_current());
    }
}
