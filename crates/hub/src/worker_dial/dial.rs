use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use connection_iroh::Connection;
use hub_endpoint::{LOOPBACK_PORTS, Ports};
use protocol::client::{ApiError, ErrorCode};
use protocol::dialing::{HubAddress, Ticket, TicketSecret, WorkerTicket};
use protocol::model::InstanceId;
use providers::WorkerReach;
use tokio::sync::watch;

use super::Dialed;
use super::arrivals::Arrivals;
use super::endpoints::Endpoints;
use crate::remote::random_text;
use crate::store::Store;
use crate::worker_link::Carrier;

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
    /// restarts, and a provider's worker, with no address file and no relay in a test, would never find that hub again.
    /// Two each, so one taken by something outside the run leaves the other. `None` past the last port.
    #[cfg(any(test, feature = "testing"))]
    #[must_use]
    pub fn for_a_test(first: u16) -> Option<Self> {
        let half = Self::FOR_A_TEST / 2;
        let (middle, end) = (first.checked_add(half)?, first.checked_add(Self::FOR_A_TEST)?);
        Some(Self { loopback: Ports::new(first..middle)?, relayed: Ports::new(middle..end)? })
    }
}

/// Where the workers of a hub that keeps everything in memory arrive: a [`Provider`](providers::Provider) holding a
/// clone hands it each worker's end of a `tokio::io::DuplexStream`, which the hub links as it does a dialed worker.
#[derive(Clone)]
pub struct InMemoryDial {
    /// Where each worker's ticket says the hub is, which a worker that arrives through this never reads.
    hub: HubAddress,
    arrivals: Arc<Arrivals>,
}

impl InMemoryDial {
    pub fn new(hub: HubAddress) -> Self {
        Self { hub, arrivals: Arc::default() }
    }

    /// Delivers the hub's end of the stream of `instance_id`'s worker. The worker stops once the receiver it's given
    /// turns true, as the hub stops or links another, and sends true on the sender as it ends. One that arrives once
    /// the hub has begun to stop is told to stop at once, as one that dials then is refused.
    pub fn arrive(
        &self,
        instance_id: InstanceId,
        stream: tokio::io::DuplexStream,
    ) -> (watch::Receiver<bool>, watch::Sender<bool>) {
        let (stop_tx, stop_rx) = watch::channel(false);
        let (ended_tx, ended_rx) = watch::channel(false);
        let (reader, writer) = tokio::io::split(stream);
        self.arrivals.arrive(Dialed {
            instance_id,
            carrier: Carrier::InMemory { stop: stop_tx, ended: ended_rx },
            reader: Box::new(reader),
            writer: Box::new(writer),
        });
        (stop_rx, ended_tx)
    }
}

/// The hub's worker admission surface: its [`Endpoints`], or, in a hub that keeps everything in memory, the
/// [`Arrivals`] an [`InMemoryDial`] fills, with nothing bound on the network or the disk.
pub(crate) struct WorkerDial {
    reach: Reach,
    store: Arc<Store>,
    arrivals: Arc<Arrivals>,
}

enum Reach {
    Endpoints(Arc<Endpoints>),
    InMemory { hub: HubAddress },
}

impl WorkerDial {
    /// Has the workers `endpoints` admit.
    pub(crate) fn over(endpoints: Arc<Endpoints>) -> Self {
        let (store, arrivals) = (endpoints.store.clone(), endpoints.arrivals.clone());
        Self { reach: Reach::Endpoints(endpoints), store, arrivals }
    }

    pub(crate) fn in_memory(store: Arc<Store>, dial: InMemoryDial) -> Self {
        let InMemoryDial { hub, arrivals } = dial;
        Self { reach: Reach::InMemory { hub }, store, arrivals }
    }

    /// Has workers able to reach the hub through `endpoint`, which those that arrive in memory always are.
    pub(crate) async fn ensure_listening(&self, endpoint: Endpoint) -> Result<(), ApiError> {
        match &self.reach {
            Reach::Endpoints(endpoints) => endpoints.listen(endpoint).await.map(|_| ()),
            Reach::InMemory { .. } => Ok(()),
        }
    }

    /// Recorded on its record first, so the hub admits a worker that dials with it after a restart too, and none with
    /// an earlier ticket of the instance's that went unused.
    pub(crate) async fn ticket(&self, instance_id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        let hub = match &self.reach {
            Reach::Endpoints(endpoints) => endpoints.listen(endpoint).await?.address().await,
            Reach::InMemory { hub } => hub.clone(),
        };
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
        match &self.reach {
            Reach::Endpoints(endpoints) => endpoints.refusing.store(true, Ordering::SeqCst),
            // Nothing dials it to be refused, so what its workers' provider hands it is.
            Reach::InMemory { .. } => self.arrivals.refuse(),
        }
    }
}
