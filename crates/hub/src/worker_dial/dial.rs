use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use client_endpoint::Connection;
use dialing::{Clients, HubEndpoint, LOOPBACK_PORTS, Ports, Relays};
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{Ticket, TicketSecret, WorkerTicket};
use protocol::model::InstanceId;
use protocol::paths::{
    AUTHORIZED_CLIENTS_FILE, LOOPBACK_WORKER_ADDRESS_FILE, LOOPBACK_WORKER_ENDPOINT_FILE, WORKER_ENDPOINT_FILE,
};
use providers::WorkerReach;
use tokio::sync::{OnceCell, mpsc};
use tracing::warn;

use super::Dialed;
use super::arrivals::Arrivals;
use crate::remote::random_text;
use crate::store::Store;

/// A connection to serve that isn't a worker's, and the endpoint it came to: a client on
/// [`protocol::dialing::CLIENT_ALPN`], or a device that's pairing on [`protocol::dialing::PAIR_ALPN`], which only the
/// endpoint with relays accepts.
pub(crate) struct Arrived {
    pub(crate) connection: Connection,
    pub(crate) endpoint: Endpoint,
}

/// Which of the hub's endpoints a worker dials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Endpoint {
    /// With no relay and no port mapping, so a hub whose workers are all on its machine reaches nothing beyond
    /// loopback.
    Loopback,
    Relayed,
}

impl Endpoint {
    /// `None` for workers that don't dial.
    pub(crate) fn dialed_by(reach: WorkerReach) -> Option<Self> {
        match reach {
            WorkerReach::Loopback => Some(Self::Loopback),
            WorkerReach::Relayed => Some(Self::Relayed),
            WorkerReach::Command => None,
        }
    }
}

/// Where it has no relays, as the loopback one never has, and a test's relayed one hasn't either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndpointPorts {
    pub loopback: Ports,
    pub relayed: Ports,
}

impl EndpointPorts {
    #[cfg(any(test, feature = "testing"))]
    pub const FOR_A_TEST: u16 = 4;
    pub const PRODUCT: Self = Self { loopback: LOOPBACK_PORTS, relayed: LOOPBACK_PORTS };

    /// Ports no other hub of the run is given, since a test's hub could otherwise take the port another's kept while it
    /// restarts, and an adapter's worker, with no address file and no relay in a test, would never find that hub again.
    /// Two each, so one taken by something outside the run leaves the other. `None` past the last port.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn for_a_test(first: u16) -> Option<Self> {
        let half = Self::FOR_A_TEST / 2;
        let (middle, end) = (first.checked_add(half)?, first.checked_add(Self::FOR_A_TEST)?);
        Some(Self { loopback: Ports::new(first..middle)?, relayed: Ports::new(middle..end)? })
    }
}

/// The hub's two endpoints, each bound the first time it's wanted, so a hub that has made no ticket for a worker on
/// another machine, and has no paired device, never reaches a relay. The loopback one is wanted as the hub starts, for
/// the clients on its machine. Binding one leaves the other's connections as they are. Both admit workers and clients
/// the same way; only the one with relays also takes a device that's pairing.
pub(crate) struct WorkerDial {
    loopback: OneEndpoint,
    relayed: OneEndpoint,
    store: Arc<Store>,
    arrivals: Arc<Arrivals>,
    refusing: Arc<AtomicBool>,
    /// The clients either endpoint admitted, and the devices that are pairing, which whoever serves them takes from
    /// [`WorkerDial::take_clients`].
    clients: mpsc::UnboundedSender<Arrived>,
    arrived: Mutex<Option<mpsc::UnboundedReceiver<Arrived>>>,
}

struct OneEndpoint {
    key_file: PathBuf,
    relays: Relays,
    ports: Ports,
    address_file: Option<PathBuf>,
    /// The clients it admits, as `dialing::client_list` says.
    clients: Clients,
    bound: OnceCell<Arc<HubEndpoint>>,
}

impl WorkerDial {
    pub(crate) fn new(dir: &Path, relays: Relays, ports: EndpointPorts, store: Arc<Store>) -> Self {
        let one = |file: &str, relays, ports, address_file: Option<&str>, pairing: bool| OneEndpoint {
            key_file: dir.join(file),
            relays,
            ports,
            address_file: address_file.map(|file| dir.join(file)),
            clients: Clients { list: dir.join(AUTHORIZED_CLIENTS_FILE), pairing },
            bound: OnceCell::new(),
        };
        let (clients, arrived) = mpsc::unbounded_channel();
        Self {
            loopback: one(
                LOOPBACK_WORKER_ENDPOINT_FILE,
                Relays::None,
                ports.loopback,
                Some(LOOPBACK_WORKER_ADDRESS_FILE),
                false,
            ),
            relayed: one(WORKER_ENDPOINT_FILE, relays, ports.relayed, None, true),
            store,
            arrivals: Arc::default(),
            refusing: Arc::default(),
            clients,
            arrived: Mutex::new(Some(arrived)),
        }
    }

    /// The file that lists the clients both endpoints admit.
    pub(crate) fn client_list(&self) -> &Path {
        &self.loopback.clients.list
    }

    fn one(&self, endpoint: Endpoint) -> &OneEndpoint {
        match endpoint {
            Endpoint::Loopback => &self.loopback,
            Endpoint::Relayed => &self.relayed,
        }
    }

    pub(crate) async fn listen(&self, endpoint: Endpoint) -> Result<&Arc<HubEndpoint>, ApiError> {
        let one = self.one(endpoint);
        one.bound
            .get_or_try_init(|| async {
                let bound = Arc::new(
                    HubEndpoint::bind(&one.key_file, one.relays.clone(), one.ports.clone(), Some(&one.clients))
                        .await?,
                );
                if let Some(file) = &one.address_file {
                    // A worker that can't read it still dials where its ticket says, as it did before.
                    if let Err(e) = dialing::address_file::write(file, &bound.address().await) {
                        warn!(name: "endpoint.address_unwritten", error = %e, "Couldn't write where the hub's loopback endpoint is");
                    }
                }
                let (store, arrivals, refusing) = (self.store.clone(), self.arrivals.clone(), self.refusing.clone());
                tokio::spawn(super::admitting::admit(bound.clone(), endpoint, store, arrivals, refusing, self.clients.clone()));
                Ok::<_, dialing::DialError>(bound)
            })
            .await
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("the hub's endpoint for workers: {e}")))
    }

    /// The clients that either endpoint admits from now on, each with the connection it dialed, which carries the
    /// client protocol on the first stream it opens, and the devices that are pairing. Given once, to whoever serves
    /// them.
    pub(crate) fn take_clients(&self) -> Option<mpsc::UnboundedReceiver<Arrived>> {
        self.arrived.lock().take()
    }

    #[cfg(test)]
    pub(crate) fn is_bound(&self, endpoint: Endpoint) -> bool {
        self.one(endpoint).bound.initialized()
    }

    /// Recorded on its record first, so the hub admits a worker that dials with it after a restart too, and none with
    /// an earlier ticket of the instance's that went unused.
    pub(crate) async fn ticket(&self, instance_id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        let hub = self.listen(endpoint).await?.address().await;
        let secret = TicketSecret::from(random_text::<32>()?);
        let (store, id, recorded) = (self.store.clone(), instance_id.clone(), secret.clone());
        let recorded = tokio::task::spawn_blocking(move || store.instance_ticket(&id, &recorded))
            .await
            .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))??;
        if !recorded {
            return Err(ApiError::new(ErrorCode::NotFound, format!("the hub has no record of instance {instance_id}")));
        }
        Ok(WorkerTicket::from(&Ticket { hub, secret }))
    }

    pub(crate) async fn worker(&self, instance_id: &InstanceId, within: Duration) -> Option<Dialed> {
        self.arrivals.take(instance_id, within).await
    }

    pub(crate) async fn dialed_again(&self, instance_id: &InstanceId) {
        self.arrivals.dialed_again(instance_id).await;
    }

    /// A worker the hub leaves for the next dials again as soon as its connection ends, and one admitted then would be
    /// cut off as the hub goes. Refused, it dials until the next hub is there.
    pub(crate) fn refuse_more(&self) {
        self.refusing.store(true, Ordering::SeqCst);
    }

    pub(crate) async fn close(&self) {
        for one in [&self.loopback, &self.relayed] {
            if let Some(bound) = one.bound.get() {
                bound.close().await;
            }
        }
    }
}
