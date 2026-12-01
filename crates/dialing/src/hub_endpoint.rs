use std::net::{Ipv4Addr, SocketAddr};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use iroh::endpoint::PortmapperConfig;
use iroh::endpoint::presets;
use iroh::{Endpoint, RelayMode};
use protocol::dialing::{CLIENT_ALPN, HubAddress, PAIR_ALPN, WORKER_ALPN};
use tracing::{info, warn};

use crate::{DialError, Relays, client_list, key_file};

/// How long a ticket waits for the hub's endpoint to reach its relay, so the ticket names it. A hub whose relay is out
/// of reach still makes one, with its direct addresses alone, so a worker on its network still reaches it.
const ONLINE_WITHIN: Duration = Duration::from_secs(5);

/// How long the hub tries to bind the port its endpoint had before it takes another, which a worker that dials it
/// again then reaches only through the relay, or, on loopback, not at all.
const BOUND_AGAIN_WITHIN: Duration = Duration::from_secs(2);

/// The UDP ports a loopback endpoint binds, below the range any of the systems the hub runs on gives out for ephemeral
/// ports: Linux's starts at 32768, and macOS's and Windows' at 49152, and above the ports a system keeps for its own
/// services. So no socket the system gives a port of its own choosing takes the port while the hub restarts. Another
/// hub on the machine draws from the same range, though, and can take it then, as can a program that binds one of
/// these by number. A local worker, with no relay to fall back on, then finds the hub at the port it moved to by the
/// address file the hub writes, as `crate::address_file` says.
pub const LOOPBACK_PORTS: Ports = Ports(20_000..32_768);

/// UDP ports a hub's endpoint binds, of which there's always at least one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ports(Range<u16>);

impl Ports {
    /// The ports of `range`, or `None` for a range with none.
    #[must_use]
    pub fn new(range: Range<u16>) -> Option<Self> {
        (!range.is_empty()).then_some(Self(range))
    }

    #[must_use]
    pub fn contains(&self, port: u16) -> bool {
        self.0.contains(&port)
    }
}

/// How many ports of its range a loopback endpoint tries before it gives up.
const LOOPBACK_TRIES: u16 = 64;

/// What an endpoint admits besides workers: the clients on a list, as [`client_list`] says, and, if it's the one a device
/// reaches the hub through, a device that's pairing.
#[derive(Clone, Debug)]
pub struct Clients {
    /// The file that lists their keys. The same list for every endpoint, so a key is admitted on each or on none.
    pub list: PathBuf,
    /// Whether it also accepts [`PAIR_ALPN`], on which a device that isn't listed says the code from its pairing link.
    /// Such a connection is admitted by that code and not by the list, which it doesn't loosen: a key on no list is
    /// still refused on [`CLIENT_ALPN`] in the handshake.
    pub pairing: bool,
}

/// The hub's end: one endpoint, which every worker dials, by the key kept in the data directory, and, if it's given a
/// list of clients, those on it.
pub struct HubEndpoint {
    endpoint: Endpoint,
    relays: Relays,
}

impl HubEndpoint {
    /// Binds the endpoint with the key at `key_file`, made first if there's none, on the UDP port it bound last, or on
    /// another if that one's taken, which it keeps for next time. One with no relays takes a port in `ports`. One given
    /// `clients` also accepts [`CLIENT_ALPN`], and refuses a client whose key isn't on its list in the handshake,
    /// before it can open a stream.
    pub async fn bind(
        key_file: &Path,
        relays: Relays,
        ports: Ports,
        clients: Option<&Clients>,
    ) -> Result<Self, DialError> {
        let (key, port) = key_file::read_or_make(key_file)?;
        let endpoint = match port {
            Some(kept) => match bind_again(&key, &relays, kept, clients).await {
                Ok(endpoint) => endpoint,
                Err(e) => {
                    warn!(name: "endpoint.port_taken", port = kept, error = %e, "Couldn't bind the port the hub's endpoint had, so it takes another");
                    bind_another(&key, &relays, ports, clients).await?
                }
            },
            None => bind_another(&key, &relays, ports, clients).await?,
        };
        let bound = endpoint.bound_sockets().iter().find(|socket| socket.is_ipv4()).map(SocketAddr::port);
        if bound != port {
            key_file::write(key_file, &key, bound)?;
        }
        info!(name: "endpoint.bound", key = %endpoint.id(), port = ?bound, "Bound the endpoint workers dial");
        Ok(Self { endpoint, relays })
    }

    /// Where it is now, for a ticket, once it has reached its relay or given up waiting to.
    pub async fn address(&self) -> HubAddress {
        if self.relays.any() && tokio::time::timeout(ONLINE_WITHIN, self.endpoint.online()).await.is_err() {
            warn!(name: "endpoint.offline", "The hub's endpoint hasn't reached its relay, so a ticket names its direct addresses alone");
        }
        let addr = self.endpoint.addr();
        HubAddress {
            key: addr.id.to_string(),
            relay: addr.relay_urls().next().map(ToString::to_string),
            direct: addr.ip_addrs().copied().collect(),
        }
    }

    /// The next connection a worker opens, or `None` once the endpoint is closed.
    pub async fn accept(&self) -> Option<iroh::endpoint::Incoming> {
        self.endpoint.accept().await
    }

    /// Closes every connection, telling each worker so.
    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

/// Binds `port` again, trying for [`BOUND_AGAIN_WITHIN`], since the endpoint that had it may not have let it go yet,
/// as when a hub restarts at once.
#[expect(clippy::disallowed_methods, reason = "the pace between tries to bind a port that's still being let go of")]
async fn bind_again(
    key: &iroh::SecretKey,
    relays: &Relays,
    port: u16,
    clients: Option<&Clients>,
) -> Result<Endpoint, DialError> {
    let deadline = tokio::time::Instant::now() + BOUND_AGAIN_WITHIN;
    loop {
        match bind(key, relays, port, clients).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) if tokio::time::Instant::now() >= deadline => return Err(e),
            Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
}

/// Binds a port of its own choosing: any the system gives, or, on loopback, the first of `ports` that's free, from one
/// the key picks, so hubs with different keys mostly try different ones.
async fn bind_another(
    key: &iroh::SecretKey,
    relays: &Relays,
    Ports(range): Ports,
    clients: Option<&Clients>,
) -> Result<Endpoint, DialError> {
    if relays.any() {
        return bind(key, relays, 0, clients).await;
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
        match bind(key, relays, port, clients).await {
            Ok(endpoint) => return Ok(endpoint),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| DialError::Bind("no port to try".into())))
}

async fn bind(
    key: &iroh::SecretKey,
    relays: &Relays,
    port: u16,
    clients: Option<&Clients>,
) -> Result<Endpoint, DialError> {
    let mut alpns = vec![WORKER_ALPN.to_vec()];
    let mut builder = Endpoint::builder(presets::Minimal).secret_key(key.clone());
    if let Some(clients) = clients {
        alpns.push(CLIENT_ALPN.to_vec());
        if clients.pairing {
            alpns.push(PAIR_ALPN.to_vec());
        }
        builder = builder.hooks(client_list::OnTheList::new(&clients.list));
    }
    let builder = builder.alpns(alpns);
    let builder = match relays.urls().map_err(|e| DialError::Bind(e.to_string()))? {
        Some(urls) => builder.relay_mode(urls.mode()).bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))),
        None => builder
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, port))),
    };
    let builder = builder.map_err(|e| DialError::Bind(e.to_string()))?;
    builder.bind().await.map_err(|e| DialError::Bind(e.to_string()))
}
