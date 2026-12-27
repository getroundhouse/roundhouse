//! The clients that let this hub use the computers they're on. An offer lasts as long as the connection that made it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::computer::{ClientTarget, Offer, Refusal};
use protocol::model::{ClientDevice, DeviceId};
use tokio::sync::watch;

use crate::incoming::ClientAccess;

/// A computer an agent can ask to use now.
pub(in crate::hub) struct Offered {
    pub(super) target: ClientTarget,
    pub(super) name: String,
    pub(super) client: rrpc::Client,
    access: ClientAccess,
    gone: watch::Sender<bool>,
}

impl Offered {
    pub(super) fn device(&self) -> ClientDevice {
        ClientDevice { id: self.target.device.clone(), name: self.name.clone() }
    }

    /// Ends once the client disconnects, or withdraws or replaces the offer.
    pub(super) async fn gone(&self) {
        let _ = self.gone.subscribe().wait_for(|gone| *gone).await;
    }
}

#[derive(Default)]
pub(super) struct Offers {
    connected: Mutex<HashMap<DeviceId, Device>>,
    next: AtomicU64,
    changes: watch::Sender<()>,
}

#[derive(Default)]
struct Device {
    links: Vec<u64>,
    said: Said,
}

/// What the device's links last said, whichever of them said it.
#[derive(Default)]
enum Said {
    /// A client that has just connected says what it offers next, and an earlier build never does.
    #[default]
    Nothing,
    Off,
    On(u64, Arc<Offered>),
}

impl Device {
    fn say(&mut self, said: Said) {
        if let Said::On(_, before) = std::mem::replace(&mut self.said, said) {
            before.gone.send_replace(true);
        }
    }

    fn offered(&self) -> Option<&Arc<Offered>> {
        let Said::On(_, offered) = &self.said else { return None };
        // Its key can have been revoked before its connection closes.
        offered.access.registered().is_ok().then_some(offered)
    }
}

/// One client's connection, over which it makes its offer and the hub calls it.
pub(crate) struct ClientLink {
    offers: Arc<Offers>,
    id: u64,
    device: ClientDevice,
    access: ClientAccess,
    client: rrpc::Client,
}

/// Ends the connection's offer when dropped, whatever still holds its [`ClientLink`].
pub(crate) struct Joined(pub(crate) Arc<ClientLink>);

impl Drop for Joined {
    fn drop(&mut self) {
        let ClientLink { offers, id, device, .. } = &*self.0;
        let mut connected = offers.connected.lock();
        if let Some(entry) = connected.get_mut(&device.id) {
            entry.links.retain(|link| link != id);
            if matches!(&entry.said, Said::On(link, _) if link == id) {
                entry.say(Said::Nothing);
            }
            if entry.links.is_empty() {
                connected.remove(&device.id);
            }
        }
        drop(connected);
        offers.changes.send_replace(());
    }
}

impl ClientLink {
    pub(in crate::hub) fn device(&self) -> &DeviceId {
        &self.device.id
    }

    /// Replaces the device's offer, from this link or an earlier one.
    pub(super) fn offer(&self, offer: Option<Offer>) -> Result<(), Refusal> {
        let mut connected = self.offers.connected.lock();
        let entry = connected.get_mut(&self.device.id).filter(|entry| entry.links.contains(&self.id));
        let entry = entry.ok_or(Refusal::NotConnected)?;
        let Some(offer) = offer else {
            entry.say(Said::Off);
            drop(connected);
            self.offers.changes.send_replace(());
            return Ok(());
        };
        // Repeating it leaves what's waiting on it alone.
        if matches!(&entry.said, Said::On(link, offered) if *link == self.id && offered.target.access == offer.access) {
            return Ok(());
        }
        let offered = Offered {
            target: ClientTarget { device: self.device.id.clone(), access: offer.access },
            name: self.device.name.clone(),
            client: self.client.clone(),
            access: self.access.clone(),
            gone: watch::Sender::new(false),
        };
        entry.say(Said::On(self.id, Arc::new(offered)));
        drop(connected);
        self.offers.changes.send_replace(());
        Ok(())
    }
}

impl Offers {
    /// `client` calls the client back over the connection it dialed.
    pub(super) fn join(self: &Arc<Self>, device: ClientDevice, access: ClientAccess, client: rrpc::Client) -> Joined {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.connected.lock().entry(device.id.clone()).or_default().links.push(id);
        Joined(Arc::new(ClientLink { offers: Arc::clone(self), id, device, access, client }))
    }

    /// The device's computer, if it lets this hub use it now.
    pub(super) fn of(&self, device: &DeviceId) -> Result<Arc<Offered>, Refusal> {
        let connected = self.connected.lock();
        let entry = connected.get(device).ok_or(Refusal::NotConnected)?;
        entry.offered().cloned().ok_or(Refusal::AccessOff)
    }

    /// The same computer, under the access it gave when it was approved.
    pub(super) fn still(&self, target: &ClientTarget) -> Result<Arc<Offered>, Refusal> {
        let offered = self.of(&target.device)?;
        if offered.target == *target { Ok(offered) } else { Err(Refusal::TargetChanged) }
    }

    /// A request that lapsed because its computer went says so.
    pub(super) fn instead_of(&self, refusal: Refusal, target: &ClientTarget) -> Refusal {
        if refusal != Refusal::Expired {
            return refusal;
        }
        self.still(target).err().unwrap_or(refusal)
    }

    /// As [`Self::still`], waiting for a client that has disconnected to come back.
    pub(super) async fn back(&self, target: &ClientTarget) -> Result<Arc<Offered>, Refusal> {
        let mut changes = self.changes.subscribe();
        loop {
            match self.still(target) {
                Err(Refusal::NotConnected) => {}
                Err(Refusal::AccessOff) if !self.is_off(&target.device) => {}
                found => return found,
            }
            changes.changed().await.map_err(|_| Refusal::NotConnected)?;
        }
    }

    fn is_off(&self, device: &DeviceId) -> bool {
        self.connected.lock().get(device).is_some_and(|device| matches!(device.said, Said::Off))
    }

    pub(super) fn all(&self) -> Vec<Arc<Offered>> {
        let connected = self.connected.lock();
        let mut all: Vec<_> = connected.values().filter_map(Device::offered).cloned().collect();
        all.sort_by(|a, b| (&a.name, a.target.device.as_str()).cmp(&(&b.name, b.target.device.as_str())));
        all
    }
}
