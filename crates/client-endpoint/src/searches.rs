//! A client shares an endpoint across hubs. Scope discovery to the lifetime of each dial.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use connection_iroh::address_lookup::{Error, Item};
use connection_iroh::nearby::browse;
use connection_iroh::{AddressLookup, EndpointId};
use n0_future::boxed::BoxStream;
use parking_lot::Mutex;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::{DiscoveryKey, nearby};

// Leave time for iroh to try late answers before the handshake deadline.
const SEARCH_WITHIN: Duration = Duration::from_secs(6);

#[derive(Clone, Default)]
pub(crate) struct Searches(Arc<Mutex<BTreeMap<EndpointId, Weak<Search>>>>);

pub(crate) struct Search {
    key: DiscoveryKey,
    ends: watch::Sender<()>,
}

impl Searches {
    pub(crate) fn begin(&self, hub: EndpointId, key: DiscoveryKey) -> Arc<Search> {
        let mut active = self.0.lock();
        active.retain(|_, search| search.strong_count() != 0);
        if let Some(search) = active.get(&hub).and_then(Weak::upgrade) {
            return search;
        }
        let search = Arc::new(Search { key, ends: watch::Sender::new(()) });
        active.insert(hub, Arc::downgrade(&search));
        search
    }

    fn current(&self, hub: EndpointId) -> Option<(DiscoveryKey, watch::Receiver<()>)> {
        let active = self.0.lock();
        let search = active.get(&hub)?.upgrade()?;
        Some((search.key.clone(), search.ends.subscribe()))
    }
}

impl fmt::Debug for Searches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Searches")
    }
}

impl AddressLookup for Searches {
    fn resolve(&self, hub: EndpointId) -> Option<BoxStream<Result<Item, Error>>> {
        let (key, ends) = self.current(hub)?;
        Some(nearby::candidates(hub, browse(key)?, Instant::now() + SEARCH_WITHIN, ends))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn each_hub_stops_browsing_when_its_last_dial_ends() {
        let searches = Searches::default();
        let first = connection_iroh::SecretKey::generate().public();
        let second = connection_iroh::SecretKey::generate().public();
        let key = DiscoveryKey::from_bytes([1; 32]);
        let a = searches.begin(first, key.clone());
        let b = searches.begin(first, key);
        assert!(searches.resolve(second).is_none());
        let c = searches.begin(second, DiscoveryKey::from_bytes([2; 32]));
        let (_, end) = searches.current(first).unwrap();
        drop(a);
        assert!(end.has_changed().is_ok());
        drop(b);
        assert!(end.has_changed().is_err());
        assert!(searches.resolve(first).is_none());
        assert_eq!(searches.current(second).unwrap().0.as_bytes(), &[2; 32]);
        drop(c);
        assert!(searches.resolve(second).is_none());
    }
}
