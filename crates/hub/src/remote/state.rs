//! Pairing codes, and the connections each client the hub admits by its key has open, so revoking one can close them.
//! What a request does with these is in `hub::devices`.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::DeviceId;
use protocol::pairing::Device;
use ring::rand::SecureRandom;
use tokio::sync::{Mutex as AsyncMutex, Notify, Semaphore, watch};

use super::codes::Codes;
use crate::error::internal;

/// How long a pairing code works.
const PAIRING_LIFE: Duration = Duration::from_mins(10);

/// How many devices can be pairing at once. A phone pairs within a second of connecting, so this leaves room for
/// several at once, and one more is closed straight away.
pub(crate) const MAX_UNAUTHENTICATED: usize = 16;

pub(crate) struct Remote {
    pub(crate) pairing_life: Duration,
    /// Held while clients or codes change, and while a client is noted as connected, so each sees the others' changes
    /// whole: a revoke can't miss a connection that's being noted.
    pub(crate) changing: AsyncMutex<()>,
    pub(crate) codes: Mutex<Codes>,
    /// Woken when a device pairs.
    pub(crate) paired: Notify,
    /// Each client's open connections, by its key, and how to close each one.
    connections: Mutex<HashMap<DeviceId, HashMap<u64, Revoke>>>,
    next_connection: AtomicU64,
    /// A place for each device that's pairing, up to [`MAX_UNAUTHENTICATED`].
    pub(crate) unauthenticated: Arc<Semaphore>,
}

/// Set when a connection's device is revoked. The connection holds it from when it's accepted, and watches it around
/// everything it does, so revoking closes it however it's waiting, such as on a device that has stopped reading.
pub(crate) type Revoke = Arc<watch::Sender<bool>>;

/// One connection's claim to be a device.
pub(crate) struct DeviceLink {
    pub(crate) device_id: DeviceId,
    /// What the device called itself when it paired.
    pub(crate) device_name: String,
    connection: u64,
}

impl Remote {
    pub(crate) fn new() -> Remote {
        Remote {
            pairing_life: pairing_life(),
            changing: AsyncMutex::new(()),
            codes: Mutex::new(Codes::default()),
            paired: Notify::new(),
            connections: Mutex::new(HashMap::new()),
            next_connection: AtomicU64::new(1),
            unauthenticated: Arc::new(Semaphore::new(MAX_UNAUTHENTICATED)),
        }
    }

    /// Notes a connection as this device's, so revoking the device sets the connection's `revoke`.
    pub(crate) fn connected(&self, device: &Device, revoke: &Revoke) -> DeviceLink {
        let connection = self.next_connection.fetch_add(1, Ordering::Relaxed);
        self.connections.lock().entry(device.id.clone()).or_default().insert(connection, revoke.clone());
        DeviceLink { device_id: device.id.clone(), device_name: device.name.clone(), connection }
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

    /// Closes every connection this device has open.
    pub(crate) fn close_all(&self, device_id: &DeviceId) {
        for (_, revoke) in self.connections.lock().remove(device_id).unwrap_or_default() {
            revoke.send_replace(true);
        }
    }

    pub(crate) fn connection_count(&self, device_id: &DeviceId) -> u32 {
        self.connections.lock().get(device_id).map_or(0, |open| u32::try_from(open.len()).unwrap_or(u32::MAX))
    }
}

/// `N` random bytes, in unpadded base64url.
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
