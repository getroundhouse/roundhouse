use std::sync::{Arc, OnceLock, Weak};

use protocol::dialing::{HubAddress, WorkerTicket};
use rrpc_runtime::{Connection, Duplex};
use tracing::warn;

use crate::hub::Hub;

/// Where the workers of a hub that keeps everything in memory arrive. A [`Provider`](providers::Provider) holding a
/// clone hands it the hub's end of each worker's connection.
#[derive(Clone)]
pub struct InMemoryDial {
    /// Where each worker's ticket says the hub is, which a worker that arrives through this never reads.
    address: HubAddress,
    hub: Arc<OnceLock<Weak<Hub>>>,
}

impl InMemoryDial {
    pub fn new(address: HubAddress) -> Self {
        Self { address, hub: Arc::default() }
    }

    pub(crate) fn address(&self) -> &HubAddress {
        &self.address
    }

    /// Before the hub asks its provider for a worker.
    pub(crate) fn reaches(&self, hub: &Arc<Hub>) {
        let _ = self.hub.set(Arc::downgrade(hub));
    }

    /// Admits a worker as a hub does one that dials over the network. `ticket` is the one its provider was started
    /// with. `transport` is negotiated for Worker 7 with the hub as the responder, and its peer is what the worker is
    /// known by, so it has to be the same each time that worker dials. It closes if the hub refuses it.
    pub fn dial(&self, ticket: &WorkerTicket, transport: impl Duplex) {
        let Some(hub) = self.hub.get().and_then(Weak::upgrade) else { return transport.close() };
        let secret = match ticket.read() {
            Ok(ticket) => ticket.secret,
            Err(error) => {
                warn!(name: "dialed.ticket_unread", %error, "Couldn't read an in-memory worker's ticket");
                return transport.close();
            }
        };
        let worker = String::from_utf8_lossy(&transport.peer()).into_owned();
        tokio::spawn(async move {
            match hub.admit_worker_on(worker, secret, Connection::builder(transport)).await {
                Ok(Some(link)) => hub.accept_worker_v7(link),
                Ok(None) => {}
                Err(e) => warn!(name: "dialed.failed", error = e.message, "Couldn't admit an in-memory worker"),
            }
        });
    }
}
