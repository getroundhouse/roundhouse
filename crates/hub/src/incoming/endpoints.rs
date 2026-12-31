use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Ports, Relays};
use parking_lot::Mutex;
use protocol::client::startup::{Startup, StartupFailure};
use protocol::client::{ApiError, ErrorCode};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, LOOPBACK_WORKER_ENDPOINT_FILE, WORKER_ENDPOINT_FILE};
use providers::WorkerReach;
use tokio::sync::{OnceCell, mpsc};
use tracing::warn;

use super::routing::{self, Arrived, Routes};
use crate::hub::Hub;

/// The app looks for a hub it has started a few times a second. *Unconfirmed.*
const HEARD_WITHIN: Duration = Duration::from_secs(3);

/// Where a connection arrives at the hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Endpoint {
    /// With no relay and no port mapping, so a hub whose workers are all on its machine reaches nothing beyond
    /// loopback.
    Loopback,
    Relayed,
}

impl Endpoint {
    pub(crate) fn dialed_by(reach: WorkerReach) -> Self {
        match reach {
            WorkerReach::Loopback => Self::Loopback,
            WorkerReach::Relayed => Self::Relayed,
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

/// Each endpoint binds on first use. Both share one set of routes for the lifetime of the hub.
pub(crate) struct Endpoints {
    pub(super) discovery: super::discovery::Discovery,
    loopback: OneEndpoint,
    relayed: OneEndpoint,
    pub(super) routes: Arc<Routes>,
    workers_v8: Mutex<Option<mpsc::UnboundedReceiver<connection_iroh::Connection>>>,
    arrived: Mutex<Option<mpsc::UnboundedReceiver<Arrived>>>,
}

struct OneEndpoint {
    key_file: PathBuf,
    relays: Relays,
    ports: Ports,
    address_file: Option<PathBuf>,
    /// The clients it admits, as `hub_endpoint::client_list` says.
    clients: Clients,
    bound: OnceCell<Arc<HubEndpoint>>,
}

impl Endpoints {
    /// Keeps their keys in `dir`, and each admits the clients `client_list` lists.
    pub(crate) fn new(dir: &Path, client_list: &Path, relays: Relays, ports: EndpointPorts) -> Self {
        let one = |file: &str, relays, ports, address_file: Option<&str>, pairing: bool| OneEndpoint {
            key_file: dir.join(file),
            relays,
            ports,
            address_file: address_file.map(|file| dir.join(file)),
            clients: Clients {
                protocols: protocol::dialing::ClientProtocol::SUPPORTED,
                list: client_list.to_path_buf(),
                pairing,
            },
            bound: OnceCell::new(),
        };
        let (clients, arrived) = mpsc::unbounded_channel();
        let (dialed, workers_v8) = mpsc::unbounded_channel();
        Self {
            discovery: super::discovery::Discovery::new(dir, client_list),
            loopback: one(
                LOOPBACK_WORKER_ENDPOINT_FILE,
                Relays::None,
                ports.loopback,
                Some(LOOPBACK_WORKER_ADDRESS_FILE),
                false,
            ),
            relayed: one(WORKER_ENDPOINT_FILE, relays, ports.relayed, None, true),
            routes: Arc::new(Routes::new(dialed, clients)),
            workers_v8: Mutex::new(Some(workers_v8)),
            arrived: Mutex::new(Some(arrived)),
        }
    }

    /// A test's, with no relays, admitting the clients listed in `dir`.
    #[cfg(test)]
    pub(crate) fn in_dir(dir: &Path) -> Self {
        let client_list = dir.join(protocol::paths::AUTHORIZED_CLIENTS_FILE);
        Self::new(dir, &client_list, Relays::None, EndpointPorts::PRODUCT)
    }

    pub(crate) async fn listen(&self, endpoint: Endpoint) -> Result<&Arc<HubEndpoint>, ApiError> {
        let one = match endpoint {
            Endpoint::Loopback => &self.loopback,
            Endpoint::Relayed => &self.relayed,
        };
        one.bound
            .get_or_try_init(|| async {
                let binding = HubEndpoint::bind(&one.key_file, one.relays.clone(), one.ports.clone(), Some(&one.clients));
                // Boxed, since it's large and every call that may start a worker would carry it.
                let bound = Arc::new(Box::pin(binding).await?);
                if let Some(file) = &one.address_file {
                    // A worker that can't read it still dials where its ticket says, as it did before.
                    if let Err(e) = bound.write_address_to(file.clone()).await {
                        warn!(name: "endpoint.address_unwritten", error = %e, "Couldn't write where the hub's loopback endpoint is");
                    }
                }
                if endpoint == Endpoint::Relayed {
                    bound.announce(self.discovery.keys.subscribe());
                }
                tokio::spawn(self.routes.clone().accept(bound.clone(), endpoint));
                Ok::<_, hub_endpoint::EndpointError>(bound)
            })
            .await
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, format!("the hub's endpoint for workers: {e}")))
    }

    /// Admits each Worker 8 that dials for as long as it's polled. The hub takes it once, before it carries on with
    /// what an earlier hub left. A Worker 7 needs only the store, so it's admitted from when an endpoint binds.
    pub(crate) fn admit_workers_v8(&self, hub: Arc<Hub>) -> Option<impl Future<Output = ()> + Send + use<>> {
        let dialed = self.workers_v8.lock().take()?;
        Some(routing::admit_workers_v8(hub, dialed))
    }

    /// The hub takes this receiver once, when it is ready to serve clients and pairing requests.
    /// Worker admission can run before then.
    pub(crate) fn serve_clients(&self, hub: Arc<Hub>) -> Option<tokio::task::JoinHandle<()>> {
        let arrived = self.arrived.lock().take()?;
        self.routes.ready_for_clients();
        Some(tokio::spawn(routing::serve_clients(hub, arrived)))
    }

    /// Listens for the devices paired with this hub before its database can be used, so they hear how the start goes.
    /// `listen_if_paired` listens again if this fails.
    pub(crate) async fn listen_for_devices_early(&self) {
        self.discovery.restore().await;
        if let Err(error) = self.listen(Endpoint::Relayed).await {
            warn!(name: "device.not_listening_early", error = %error.message, "Not listening for paired devices yet");
        }
    }

    /// Tells the clients that are waiting for the hub how its start goes.
    pub(crate) fn say(&self, startup: Startup) {
        self.routes.say(startup);
    }

    /// Tells them why the hub can't start, then stops listening. It waits first, since a client can dial just after a
    /// start that failed at once.
    #[expect(clippy::disallowed_methods, reason = "the time a client has to dial a hub that can't start and hear why")]
    pub(crate) async fn say_failed(&self, why: StartupFailure) {
        self.say(Startup::Failed(why));
        tokio::time::sleep(HEARD_WITHIN).await;
        self.close().await;
    }

    #[cfg(test)]
    pub(crate) fn is_bound(&self, endpoint: Endpoint) -> bool {
        match endpoint {
            Endpoint::Loopback => self.loopback.bound.initialized(),
            Endpoint::Relayed => self.relayed.bound.initialized(),
        }
    }

    pub(crate) async fn close(&self) {
        for one in [&self.loopback, &self.relayed] {
            if let Some(bound) = one.bound.get() {
                bound.close().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::EndpointPorts;

    #[test]
    fn a_tests_ports_past_the_last_port_are_none() {
        assert!(EndpointPorts::for_a_test(u16::MAX - 2).is_none());
        let ports = EndpointPorts::for_a_test(10_000).unwrap();
        assert!(ports.loopback.contains(10_001) && !ports.loopback.contains(10_002));
        assert!(ports.relayed.contains(10_002) && ports.relayed.contains(10_003));
    }
}
