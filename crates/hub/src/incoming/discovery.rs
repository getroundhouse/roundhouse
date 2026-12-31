//! Only the device operations holding remote.changing change the published snapshot.

use std::path::{Path, PathBuf};

use connection_iroh::Connection;
use connection_iroh::nearby::{DiscoveryKey, PairedKeys};
use hub_endpoint::{EndpointError, discovery};
use tokio::sync::watch;
use tracing::warn;

use super::Incoming;

pub(super) struct Discovery {
    dir: PathBuf,
    list: PathBuf,
    pub(super) keys: watch::Sender<PairedKeys>,
}

async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> Result<T, EndpointError> + Send + 'static) -> Option<T> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(value)) => Some(value),
        Ok(Err(error)) => {
            warn!(name: "discovery.storage_failed", %error, "Couldn't access the hub's discovery keys");
            None
        }
        Err(error) => {
            warn!(name: "discovery.task_failed", %error, "Couldn't access the hub's discovery keys");
            None
        }
    }
}

impl Discovery {
    pub(super) fn new(dir: &Path, list: &Path) -> Self {
        Self { dir: dir.join("discovery"), list: list.to_owned(), keys: watch::Sender::new(PairedKeys::new()) }
    }

    pub(super) async fn restore(&self) {
        let (dir, list) = (self.dir.clone(), self.list.clone());
        let keys = on_disk(move || discovery::authorized(&dir, &list)).await.unwrap_or_default();
        self.keys.send_replace(keys);
    }
}

impl Incoming {
    pub(crate) async fn restore_discovery(&self) {
        let Self::Network { endpoints, .. } = self else { return };
        endpoints.discovery.restore().await;
    }

    pub(crate) async fn forget_discovery(&self, key: &str) {
        let Self::Network { endpoints, .. } = self else { return };
        let saved = &endpoints.discovery;
        let Ok(id) = key.parse() else { return };
        saved.keys.send_if_modified(|keys| keys.remove(&id).is_some());
        let dir = saved.dir.clone();
        on_disk(move || discovery::forget(&dir, id)).await;
    }

    pub(crate) async fn enroll(&self, dialed: &Connection, check: Option<[u8; 16]>) -> bool {
        let Self::Network { endpoints, .. } = self else { return false };
        let saved = &endpoints.discovery;
        let Ok(key) = DiscoveryKey::derive(dialed) else { return false };
        let (dir, device) = (saved.dir.clone(), dialed.remote_id());
        let connection = dialed.clone();
        let result = on_disk(move || {
            if let Some(check) = check
                && let Some(existing) = discovery::load(&dir, device)?
                && existing.check(&connection).is_ok_and(|ours| ours == check)
            {
                return Ok((existing, false));
            }
            discovery::save(&dir, device, &key)?;
            Ok((key, true))
        })
        .await;
        let Some((key, enrolled)) = result else { return false };
        // A matching key may have been unreadable at startup. Restore it without rotating the key.
        saved.keys.send_if_modified(|keys| {
            if keys.get(&device).is_some_and(|old| old.as_bytes() == key.as_bytes()) {
                return false;
            }
            keys.insert(device, key);
            true
        });
        enrolled
    }
}
