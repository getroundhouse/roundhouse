use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use connection_iroh::TransportError;
use iroh::endpoint::{Builder, PortmapperConfig, presets};
use iroh::{Endpoint, RelayMode};
use protocol::dialing::{ClientProtocol, HubAddress, PAIR_ALPN, WORKER_ALPN};
use protocol::worker::v7::WorkerV7;
use tracing::{info, warn};

use crate::{EndpointError, Relays, client_list, key_file};

const ONLINE_WITHIN: Duration = Duration::from_secs(5);

const BOUND_AGAIN_WITHIN: Duration = Duration::from_secs(2);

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

pub struct HubEndpoint {
    pub(crate) endpoint: Endpoint,
    relays: Relays,
}

#[derive(Clone, Copy)]
struct Offers<'a> {
    worker: &'static [u8],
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
        Self::bind_offering(key_file, relays, ports, Offers { worker: WORKER_ALPN, clients }).await
    }

    /// A separate loopback listener keeps the incomplete profile off the endpoints that serve clients and workers.
    pub async fn bind_worker_v7(key_file: &Path) -> Result<Self, EndpointError> {
        Self::bind_offering(key_file, Relays::None, LOOPBACK_PORTS, Offers { worker: WorkerV7::ALPN, clients: None })
            .await
    }

    async fn bind_offering(
        key_file: &Path,
        relays: Relays,
        ports: Ports,
        offers: Offers<'_>,
    ) -> Result<Self, EndpointError> {
        let (key, port) = key_file::read_or_make(key_file)?;
        let endpoint = match port {
            Some(kept) => match bind_with_retry(&key, &relays, kept, offers).await {
                Ok(endpoint) => endpoint,
                Err(e) => {
                    warn!(name: "endpoint.port_taken", port = kept, error = %e, "Couldn't bind the port the hub's endpoint had, so it takes another");
                    bind_another(&key, &relays, ports, offers).await?
                }
            },
            None => bind_another(&key, &relays, ports, offers).await?,
        };
        let bound = endpoint.bound_sockets().iter().find(|socket| socket.is_ipv4()).map(SocketAddr::port);
        if bound != port {
            key_file::write(key_file, &key, bound)?;
        }
        info!(name: "endpoint.bound", key = %endpoint.id(), port = ?bound, "Bound the endpoint workers dial");
        Ok(Self { endpoint, relays })
    }

    /// Waits up to `ONLINE_WITHIN` for the endpoint to reach its relay, so a ticket names it.
    pub async fn address(&self) -> HubAddress {
        if self.relays.any() && tokio::time::timeout(ONLINE_WITHIN, self.endpoint.online()).await.is_err() {
            warn!(name: "endpoint.offline", "The hub's endpoint hasn't reached its relay, so a ticket names only its direct addresses");
        }
        let addr = self.endpoint.addr();
        HubAddress {
            key: addr.id.to_string(),
            relay: addr.relay_urls().next().map(ToString::to_string),
            direct: addr.ip_addrs().copied().collect(),
        }
    }

    /// `None` once the endpoint is closed.
    pub async fn accept(&self) -> Option<iroh::endpoint::Incoming> {
        self.endpoint.accept().await
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

/// A restarting hub may still hold the saved port. With port zero, try a fresh port each time
/// in case another process took it between selection and binding both sockets.
#[expect(clippy::disallowed_methods, reason = "the pace between tries to bind a port that's still being let go of")]
async fn bind_with_retry(
    key: &iroh::SecretKey,
    relays: &Relays,
    port: u16,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    let deadline = tokio::time::Instant::now() + BOUND_AGAIN_WITHIN;
    loop {
        match bind(key, relays, port, offers).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) if tokio::time::Instant::now() >= deadline => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

/// On loopback, starts from a port the key picks, so hubs with different keys mostly try different ones.
async fn bind_another(
    key: &iroh::SecretKey,
    relays: &Relays,
    Ports(range): Ports,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    if relays.any() {
        return bind_with_retry(key, relays, 0, offers).await;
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
        match bind(key, relays, port, offers).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| TransportError::Bind("no port to try".into()).into()))
}

async fn bind(
    key: &iroh::SecretKey,
    relays: &Relays,
    port: u16,
    offers: Offers<'_>,
) -> Result<Endpoint, EndpointError> {
    let mut alpns = vec![offers.worker.to_vec()];
    let mut builder = Endpoint::builder(presets::Minimal).secret_key(key.clone());
    if let Some(clients) = offers.clients {
        alpns.extend(clients.protocols.iter().map(|protocol| protocol.alpn().to_vec()));
        if clients.pairing {
            alpns.push(PAIR_ALPN.to_vec());
        }
        builder = builder.hooks(client_list::OnTheList::new(&clients.list));
    }
    let builder = builder.alpns(alpns);
    let builder = match relays.urls().map_err(|e| TransportError::Bind(e.to_string()))? {
        Some(urls) => network_sockets(builder.relay_mode(urls.mode()), port),
        None => builder
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port))),
    };
    let builder = builder.map_err(|e| TransportError::Bind(e.to_string()))?;
    Ok(builder.bind().await.map_err(|e| TransportError::Bind(e.to_string()))?)
}

/// DNS-SD gives both address families one port. Asking iroh for port zero twice would pick
/// two independent ports. Let the OS choose one, then require both binds wherever IPv6 works.
fn network_sockets(builder: Builder, port: u16) -> Result<Builder, iroh::endpoint::InvalidSocketAddr> {
    let builder = builder.clear_ip_transports();
    let Ok(free) = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).and_then(|probe| probe.local_addr()) else {
        return builder.bind_addr((Ipv4Addr::UNSPECIFIED, port));
    };
    let port = if port == 0 { free.port() } else { port };
    builder.bind_addr((Ipv4Addr::UNSPECIFIED, port))?.bind_addr((Ipv6Addr::UNSPECIFIED, port))
}
