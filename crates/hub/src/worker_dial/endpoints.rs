use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hub_endpoint::{Clients, HubEndpoint, Ports, Relays};
use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::paths::{LOOPBACK_WORKER_ADDRESS_FILE, LOOPBACK_WORKER_ENDPOINT_FILE, WORKER_ENDPOINT_FILE};
use tokio::sync::{OnceCell, mpsc};
use tracing::warn;

use super::arrivals::Arrivals;
use super::dial::{Arrived, Endpoint, EndpointPorts};
use crate::store::Store;

/// The hub's two iroh endpoints, loopback and relayed, each bound as it's first needed. Each admits the workers whose
/// tickets the hub recorded, for the [`WorkerDial`](super::WorkerDial) made over them to hand on, and the clients
/// listed in the client list, with the devices that are pairing, for whoever serves them.
pub(crate) struct Endpoints {
    loopback: OneEndpoint,
    relayed: OneEndpoint,
    pub(super) store: Arc<Store>,
    pub(super) arrivals: Arc<Arrivals>,
    /// Set as the hub begins to stop, from when no worker is admitted.
    pub(super) refusing: Arc<AtomicBool>,
    clients: mpsc::UnboundedSender<Arrived>,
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
    pub(crate) fn new(dir: &Path, client_list: &Path, relays: Relays, ports: EndpointPorts, store: Arc<Store>) -> Self {
        let one = |file: &str, relays, ports, address_file: Option<&str>, pairing: bool| OneEndpoint {
            key_file: dir.join(file),
            relays,
            ports,
            address_file: address_file.map(|file| dir.join(file)),
            clients: Clients { list: client_list.to_path_buf(), pairing },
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

    /// A test's, with no relays, admitting the clients listed in `dir`.
    #[cfg(test)]
    pub(crate) fn in_dir(dir: &Path, store: Arc<Store>) -> Self {
        let client_list = dir.join(protocol::paths::AUTHORIZED_CLIENTS_FILE);
        Self::new(dir, &client_list, Relays::None, EndpointPorts::PRODUCT, store)
    }

    pub(crate) async fn listen(&self, endpoint: Endpoint) -> Result<&Arc<HubEndpoint>, ApiError> {
        let one = match endpoint {
            Endpoint::Loopback => &self.loopback,
            Endpoint::Relayed => &self.relayed,
        };
        one.bound
            .get_or_try_init(|| async {
                let bound = Arc::new(
                    HubEndpoint::bind(&one.key_file, one.relays.clone(), one.ports.clone(), Some(&one.clients))
                        .await?,
                );
                if let Some(file) = &one.address_file {
                    // A worker that can't read it still dials where its ticket says, as it did before.
                    if let Err(e) = hub_endpoint::address_file::write(file, &bound.address().await) {
                        warn!(name: "endpoint.address_unwritten", error = %e, "Couldn't write where the hub's loopback endpoint is");
                    }
                }
                let (store, arrivals, refusing) = (self.store.clone(), self.arrivals.clone(), self.refusing.clone());
                let clients = self.clients.clone();
                tokio::spawn(super::admitting::admit(bound.clone(), endpoint, store, arrivals, refusing, clients));
                Ok::<_, hub_endpoint::EndpointError>(bound)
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
