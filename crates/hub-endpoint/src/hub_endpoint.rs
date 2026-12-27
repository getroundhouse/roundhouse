use std::net::SocketAddr;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use connection_iroh::{
    BindEndpoint, BindSockets, Endpoint, EndpointBinder, EndpointSpec, Incoming, LiveEndpoint, OnListenerRebound,
    RecoveringListener, RelayMode, SecretKey, TransportError,
};
use parking_lot::Mutex;
use protocol::dialing::{ClientProtocol, HubAddress, PAIR_ALPN, WORKER_ALPN};
use protocol::worker::v7::WorkerV7;
use tracing::{info, warn};

use crate::announcements::Announcement;
use crate::{EndpointError, Relays, address_file, announcements, client_list, key_file};

pub(super) const ONLINE_WITHIN: Duration = Duration::from_secs(5);

const BOUND_AGAIN_WITHIN: Duration = Duration::from_secs(2);

/// Bounds how long a ticket or pairing link waits while the hub's listener is rebinding, so requests fail promptly
/// with [`EndpointError::Unavailable`] while background recovery keeps retrying.
const ADDRESS_WAIT_WITHIN: Duration = Duration::from_secs(2);

/// Below every system's ephemeral ports, which start at 32768 on Linux and 49152 on macOS and Windows, so no port the
/// system picks for a socket takes the hub's while it restarts. Another hub on the machine can, which is what the
/// address file is for.
pub const LOOPBACK_PORTS: Ports = Ports(20_000..32_768);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ports(Range<u16>);

impl Ports {
    #[must_use]
    pub fn new(range: Range<u16>) -> Option<Self> {
        (!range.is_empty()).then_some(Self(range))
    }

    #[must_use]
    pub fn contains(&self, port: u16) -> bool {
        self.0.contains(&port)
    }
}

const LOOPBACK_TRIES: u16 = 64;

/// What an endpoint admits besides workers: the clients on the list and, on the one devices reach the hub through, a
/// device that's pairing.
#[derive(Clone, Debug)]
pub struct Clients {
    /// In order of preference, including recovery and legacy connections.
    pub protocols: &'static [ClientProtocol],
    /// The same list for every endpoint, so a key is admitted on each or on none.
    pub list: PathBuf,
    /// Whether it also accepts [`PAIR_ALPN`], on which a device that isn't listed says its pairing code. That doesn't
    /// loosen the list: a key on no list is still refused on the client protocols.
    pub pairing: bool,
}

pub(super) struct HubBinder {
    key_file: PathBuf,
    key: SecretKey,
    relays: Relays,
    ports: Ports,
    worker_alpns: &'static [&'static [u8]],
    clients: Option<Clients>,
    pub(super) last_port: Mutex<Option<u16>>,
}

impl BindEndpoint for HubBinder {
    type Error = EndpointError;

    async fn bind(&self, binder: &EndpointBinder) -> Result<Endpoint, Self::Error> {
        let offers = Offers { workers: self.worker_alpns, clients: self.clients.as_ref() };
        let kept = *self.last_port.lock();
        let endpoint = match kept {
            Some(port) => match bind_with_retry(binder, &self.key, &self.relays, port, offers).await {
                Ok(endpoint) => endpoint,
                Err(e) => {
                    warn!(name: "endpoint.port_taken", port, error = %e, "Couldn't bind the port the hub's endpoint had, so it takes another");
                    bind_another(binder, &self.key, &self.relays, self.ports.clone(), offers).await?
                }
            },
            None => bind_another(binder, &self.key, &self.relays, self.ports.clone(), offers).await?,
        };
        let bound = endpoint.bound_sockets().iter().find(|socket| socket.is_ipv4()).map(SocketAddr::port);
        if bound != kept {
            // Persist before updating in-memory `last_port` so a failed write doesn't diverge from disk.
            key_file::write(&self.key_file, &self.key, bound)?;
            *self.last_port.lock() = bound;
        }
        info!(name: "endpoint.bound", key = %endpoint.id(), port = ?bound, "Bound the endpoint workers dial");
        Ok(endpoint)
    }
}

pub(super) struct HubHooks {
    relays: Relays,
    address_file: Mutex<Option<PathBuf>>,
    announcement: Mutex<Option<Announcement>>,
}

impl HubHooks {
    fn new(relays: Relays) -> Self {
        Self { relays, address_file: Mutex::new(None), announcement: Mutex::new(None) }
    }

    pub(super) fn set_announcement(&self, announcement: Announcement) {
        *self.announcement.lock() = Some(announcement);
    }

    fn set_address_file(&self, file: PathBuf) {
        *self.address_file.lock() = Some(file);
    }

    fn remove_address_file(&self) {
        if let Some(file) = self.address_file.lock().take()
            && let Err(e) = std::fs::remove_file(&file)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            warn!(name: "endpoint.address_kept", error = %e, "Couldn't remove where the hub's loopback endpoint was");
        }
    }
}

impl OnListenerRebound for HubHooks {
    async fn on_rebound(&self, endpoint: &Endpoint) {
        // Restore local address publication and LAN discovery immediately without stalling accept on relay online().
        let addr = read_hub_address(endpoint);
        if let Some(file) = self.address_file.lock().clone()
            && let Err(e) = address_file::write(&file, &addr)
        {
            warn!(name: "endpoint.address_unwritten", error = %e, "Couldn't write where the hub's loopback endpoint is");
        }
        if let Some(announcement) = self.announcement.lock().clone() {
            announcements::spawn(endpoint, announcement);
        }
        warn!(
            name: "hub_endpoint.rebound",
            key = %endpoint.id(),
            "The hub's endpoint stopped, so it bound another with the same key"
        );
    }
}

pub struct HubEndpoint {
    pub(super) listener: RecoveringListener<HubBinder, HubHooks>,
}

#[derive(Clone, Copy)]
struct Offers<'a> {
    workers: &'static [&'static [u8]],
    clients: Option<&'a Clients>,
}

impl HubEndpoint {
    /// Binds the UDP port it bound last, kept with the key at `key_file`, which is made if there's none, so a worker
    /// dialing again finds it. `ports` is used only with no relays. Given `clients`, it also accepts the listed client
    /// protocols, and refuses a client not on its list, as [`client_list`] says, in the handshake.
    pub async fn bind(
        key_file: &Path,
        relays: Relays,
        ports: Ports,
        clients: Option<&Clients>,
    ) -> Result<Self, EndpointError> {
        Self::bind_offering(key_file, relays, ports, &[WorkerV7::ALPN, WORKER_ALPN], clients.cloned()).await
    }

    /// Dedicated loopback Worker 7 listener used by Worker 7 transport tests.
    pub async fn bind_worker_v7(key_file: &Path) -> Result<Self, EndpointError> {
        Self::bind_offering(key_file, Relays::None, LOOPBACK_PORTS, &[WorkerV7::ALPN], None).await
    }

    async fn bind_offering(
        key_file: &Path,
        relays: Relays,
        ports: Ports,
        worker_alpns: &'static [&'static [u8]],
        clients: Option<Clients>,
    ) -> Result<Self, EndpointError> {
        let (key, port) = key_file::read_or_make(key_file)?;
        let hooks = HubHooks::new(relays.clone());
        let binder = HubBinder {
            key_file: key_file.to_path_buf(),
            key,
            relays,
            ports,
            worker_alpns,
            clients,
            last_port: Mutex::new(port),
        };
        let listener = RecoveringListener::bind(binder, hooks).await?;
        Ok(Self { listener })
    }

    /// Writes the current address to `file` and keeps updating `file` whenever the listener rebinds.
    pub async fn write_address_to(&self, file: PathBuf) -> Result<(), EndpointError> {
        self.listener.hooks().set_address_file(file.clone());
        address_file::write(&file, &self.address().await?)
    }

    /// Waits up to `ADDRESS_WAIT_WITHIN` for a live endpoint (and `ONLINE_WITHIN` for its relay when relayed). Returns
    /// [`EndpointError::Unavailable`] rather than hanging through failed rebinds or issuing stale/empty addresses.
    pub async fn address(&self) -> Result<HubAddress, EndpointError> {
        self.address_within(ADDRESS_WAIT_WITHIN).await
    }

    pub(crate) async fn address_within(&self, within: Duration) -> Result<HubAddress, EndpointError> {
        let deadline = tokio::time::Instant::now() + within;
        let relays_any = self.listener.hooks().relays.any();
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let endpoint = match self.listener.live_endpoint_within(remaining).await {
                LiveEndpoint::Ready(endpoint) => endpoint,
                LiveEndpoint::Unavailable => {
                    return Err(EndpointError::Unavailable("the endpoint is rebinding".into()));
                }
                LiveEndpoint::Closed => return Err(EndpointError::Unavailable("the endpoint is closed".into())),
            };
            if relays_any {
                tokio::select! {
                    () = endpoint.closed() => {}
                    result = tokio::time::timeout(ONLINE_WITHIN, endpoint.online()) => {
                        if result.is_err() {
                            warn!(name: "endpoint.offline", "The hub's endpoint hasn't reached its relay, so a ticket names only its direct addresses");
                        }
                    }
                }
            }
            if endpoint.is_usable() {
                return Ok(read_hub_address(&endpoint));
            }
            if self.listener.is_closed() {
                return Err(EndpointError::Unavailable("the endpoint is closed".into()));
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(EndpointError::Unavailable("the endpoint is rebinding".into()));
            }
        }
    }

    /// Accepts the next incoming connection, rebinding proactively if the local iroh driver stops. Returns `None` only
    /// once [`Self::close`] has been called.
    pub async fn accept(&self) -> Option<Incoming> {
        self.listener.accept().await
    }

    /// Removes the address file first, since a client whose connection closes dials again at once by that file.
    pub async fn close(&self) {
        self.listener.hooks().remove_address_file();
        self.listener.close().await;
    }

    #[cfg(any(test, feature = "testing"))]
    pub async fn simulate_driver_stop(&self) {
        self.listener.simulate_driver_stop().await;
    }
}

fn read_hub_address(endpoint: &Endpoint) -> HubAddress {
    let addr = endpoint.addr();
    HubAddress {
        key: addr.id.to_string(),
        relay: addr.relay_urls().next().map(ToString::to_string),
        direct: addr.ip_addrs().copied().collect(),
    }
}

/// A restarting hub may still hold the saved port. With port zero, try a fresh port each time
/// in case another process took it between selection and binding both sockets.
#[expect(clippy::disallowed_methods, reason = "the pace between tries to bind a port that's still being let go of")]
async fn bind_with_retry(
    binder: &EndpointBinder,
    key: &SecretKey,
    relays: &Relays,
    port: u16,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    let deadline = tokio::time::Instant::now() + BOUND_AGAIN_WITHIN;
    loop {
        match bind(binder, key, relays, port, offers).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) if tokio::time::Instant::now() >= deadline => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

/// On loopback, starts from a port the key picks, so hubs with different keys mostly try different ones.
async fn bind_another(
    binder: &EndpointBinder,
    key: &SecretKey,
    relays: &Relays,
    Ports(range): Ports,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    if relays.any() {
        return bind_with_retry(binder, key, relays, 0, offers).await;
    }
    // At least one, as `Ports` holds.
    let ports = range.end - range.start;
    let picked = key
        .public()
        .as_bytes()
        .iter()
        .fold(0u16, |picked, byte| picked.wrapping_mul(31).wrapping_add(u16::from(*byte)));
    let mut last = None;
    for tried in 0..LOOPBACK_TRIES.min(ports) {
        let port = range.start + picked.wrapping_add(tried) % ports;
        match bind(binder, key, relays, port, offers).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| TransportError::Bind("no port to try".into()).into()))
}

async fn bind(
    binder: &EndpointBinder,
    key: &SecretKey,
    relays: &Relays,
    port: u16,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    let mut alpns: Vec<Vec<u8>> = offers.workers.iter().map(|alpn| alpn.to_vec()).collect();
    if let Some(clients) = offers.clients {
        alpns.extend(clients.protocols.iter().map(|protocol| protocol.alpn().to_vec()));
        if clients.pairing {
            alpns.push(PAIR_ALPN.to_vec());
        }
    }
    let (relay, sockets, portmapper) = match relays.urls().map_err(|e| TransportError::Bind(e.to_string()))? {
        Some(urls) => (urls.mode(), BindSockets::DualStack(port), true),
        None => (RelayMode::Disabled, BindSockets::Loopback(port), false),
    };
    let spec = EndpointSpec { key: key.clone(), sockets, relay, alpns, silent_within: None, portmapper };
    let bound = match offers.clients {
        Some(clients) => binder.bind_with_hooks(spec, client_list::OnTheList::new(&clients.list)).await?,
        None => binder.bind(spec).await?,
    };
    Ok(bound)
}
