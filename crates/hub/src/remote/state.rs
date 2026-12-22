//! Pairing codes, and the connections each admitted client has open, so revoking one can close them.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::DeviceId;
use ring::rand::SecureRandom;
use tokio::sync::{Mutex as AsyncMutex, Semaphore, watch};

use super::codes::Codes;
use crate::error::internal;

const PAIRING_LIFE: Duration = Duration::from_mins(10);

/// How many devices can be pairing at once, which is room for several since a phone pairs within a second. One more is
/// closed.
pub(crate) const MAX_PAIRING: usize = 16;

pub(crate) struct Remote {
    pub(crate) pairing_life: Duration,
    /// Held while clients or codes change, and while a client is noted as connected, so each sees the others' changes
    /// whole: a revoke can't miss a connection that's being noted.
    pub(crate) changing: AsyncMutex<()>,
    pub(crate) codes: Mutex<Codes>,
    /// Each client's open connections, by its key, and how to close each one.
    connections: Mutex<HashMap<DeviceId, HashMap<u64, Revoke>>>,
    next_connection: AtomicU64,
    /// A place for each device that's pairing, up to [`MAX_PAIRING`].
    pub(crate) pairing: Arc<Semaphore>,
}

/// The registry holds the only sender so a waiting writer can tell when its connection ends.
/// Writers check the channel without locking the registry, so signal revocation before removing the connections.
type Revoke = watch::Sender<bool>;

pub(crate) struct DeviceLink {
    pub(crate) device_id: DeviceId,
    pub(crate) device_name: String,
    connection: u64,
}

#[cfg(test)]
impl DeviceLink {
    /// A link to `id` called `name`, noted as no connection, so revoking `id` doesn't close it.
    pub(crate) fn named(id: &str, name: &str) -> Self {
        Self { device_id: id.into(), device_name: name.to_string(), connection: 0 }
    }
}

impl Remote {
    pub(crate) fn new() -> Remote {
        Remote {
            pairing_life: pairing_life(),
            changing: AsyncMutex::default(),
            codes: Mutex::new(Codes::default()),
            connections: Mutex::new(HashMap::new()),
            next_connection: AtomicU64::new(1),
            pairing: Arc::new(Semaphore::new(MAX_PAIRING)),
        }
    }

    pub(crate) fn connected(&self, device_id: DeviceId, device_name: String) -> (DeviceLink, watch::Receiver<bool>) {
        let connection = self.next_connection.fetch_add(1, Ordering::Relaxed);
        let (revoke, revoked) = watch::channel(false);
        self.connections.lock().entry(device_id.clone()).or_default().insert(connection, revoke);
        (DeviceLink { device_id, device_name, connection }, revoked)
    }

    pub(crate) fn disconnected(&self, link: &DeviceLink) {
        let mut connections = self.connections.lock();
        if let Some(open) = connections.get_mut(&link.device_id) {
            open.remove(&link.connection);
            if open.is_empty() {
                connections.remove(&link.device_id);
            }
        }
    }

    pub(crate) fn close_all(&self, device_id: &DeviceId) {
        let mut connections = self.connections.lock();
        if let Some(open) = connections.get(device_id) {
            for revoke in open.values() {
                revoke.send_replace(true);
            }
            connections.remove(device_id);
        }
    }

    pub(crate) fn connection_count(&self, device_id: &DeviceId) -> u32 {
        self.connections.lock().get(device_id).map_or(0, |open| u32::try_from(open.len()).unwrap_or(u32::MAX))
    }
}

pub(crate) fn random_text<const N: usize>() -> Result<String, ApiError> {
    let mut bytes = [0u8; N];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| internal("the system's random number generator failed"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn pairing_life() -> Duration {
    PAIRING_LIFE
}
