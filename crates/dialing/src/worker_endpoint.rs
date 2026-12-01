use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr};

use std::time::Duration;

use iroh::endpoint::PortmapperConfig;
use iroh::endpoint::{Connection, IdleTimeout, QuicTransportConfig, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl};
use parking_lot::Mutex;
use protocol::dialing::{HubAddress, TicketSecret, WORKER_ALPN};
use protocol::model::InstanceId;

use crate::DialError;

/// How often a worker that dials a hub with no relay, as one on the hub's own machine does, makes sure its connection
/// is still there when nothing else crosses it.
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(1);

/// How long such a worker's connection goes without a word from the hub before the worker takes it for gone and dials
/// again. A hub that's killed says nothing, and the next one can't end what the last had, so this is how a worker finds
/// it has gone, and the next hub waits only five seconds for the workers the last one left to dial it. iroh's own 30
/// seconds is for a path across networks, which can go quiet for a while and come back.
const NO_RELAY_IDLE_WITHIN: Duration = Duration::from_secs(3);

/// How long a dial to a hub with no relay has to finish its handshake, after which it's given up and dialed again. On
/// loopback a handshake takes about a millisecond, and a few in a debug build on a busy machine, so this is a hundred
/// times that and more. It's what bounds how long a worker keeps dialing a port its hub has left: without it, a dial
/// there waits out the 3 s [`NO_RELAY_IDLE_WITHIN`], and only then does the worker read the hub's address file and find
/// it where it moved, against the 5 s the next hub waits for it. A handshake that's slower still, on a machine so busy
/// it stalls this long, is cut short and dialed again, after a pause that grows to a second, so the worker reaches its
/// hub once the machine lets a handshake through in time, and the hub drops the half it saw.
const NO_RELAY_HANDSHAKE_WITHIN: Duration = Duration::from_millis(250);

/// How a connection with no relay behaves, which a hub that's killed can't end: it's kept alive, and given up on once
/// the hub has said nothing for `idle_within`.
pub(crate) fn no_relay_transport(idle_within: Duration) -> Result<QuicTransportConfig, DialError> {
    let idle = IdleTimeout::try_from(idle_within).map_err(|e| DialError::Bind(e.to_string()))?;
    Ok(QuicTransportConfig::builder().keep_alive_interval(KEEP_ALIVE_EVERY).max_idle_timeout(Some(idle)).build())
}

/// A worker its hub admitted, with the stream the hub did so on.
pub struct Admitted {
    pub instance_id: InstanceId,
    /// Held as long as the streams are, since the connection closes once it's dropped.
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
}

/// A worker's end, which dials its hub at the address its ticket names, with a key of its own that lasts as long as
/// the process does, which the hub knows it by once it has been admitted.
pub struct WorkerEndpoint {
    pub(crate) endpoint: Endpoint,
    /// Where it dials the hub, which is where its ticket says until the hub's address file says the hub has moved.
    hub: Mutex<EndpointAddr>,
}

impl WorkerEndpoint {
    /// Binds the UDP `port`, or any if it's `None`, and advertises `external`, if it's given, as an address the hub can
    /// reach it at directly, such as the host's end of a port forwarded into a VM. It uses the relay the hub does, or
    /// none if the ticket names none. A worker given neither, whose hub is only on loopback with no relay, as a local
    /// worker's is, binds only to loopback, as that hub does, so it's never on the network, where Windows' firewall
    /// would ask whether each build's copy of the program may take connections.
    pub async fn bind(hub: &HubAddress, port: Option<u16>, external: Option<SocketAddr>) -> Result<Self, DialError> {
        let ticket = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| ticket(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        let relay = hub.relay.as_deref().map(str::parse::<RelayUrl>).transpose().map_err(|e| ticket(&e))?;
        let on_loopback = port.is_none()
            && external.is_none()
            && relay.is_none()
            && !hub.direct.is_empty()
            && hub.direct.iter().all(|direct| direct.ip().is_loopback());
        let builder = Endpoint::builder(presets::Minimal);
        let builder = if let Some(relay) = relay {
            addr = addr.with_relay_url(relay.clone());
            builder.relay_mode(RelayMode::Custom(relay.into()))
        } else {
            builder
                .relay_mode(RelayMode::Disabled)
                .portmapper_config(PortmapperConfig::Disabled)
                .transport_config(no_relay_transport(NO_RELAY_IDLE_WITHIN)?)
        };
        let builder = if on_loopback {
            builder.clear_ip_transports().bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        } else {
            builder.bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port.unwrap_or(0))))
        };
        let mut builder = builder.map_err(|e| DialError::Bind(e.to_string()))?;
        if let Some(external) = external {
            builder = builder.external_addr(external);
        }
        let endpoint = builder.bind().await.map_err(|e| DialError::Bind(e.to_string()))?;
        Ok(Self { endpoint, hub: Mutex::new(addr) })
    }

    /// A connection to the hub, which says nothing yet.
    /// A hub with no relay has [`NO_RELAY_HANDSHAKE_WITHIN`] to finish the handshake, while one dialed through a
    /// relay, across networks, has as long as iroh gives it.
    pub async fn dial(&self) -> Result<Connection, DialError> {
        let hub = self.hub.lock().clone();
        let direct = hub.relay_urls().next().is_none();
        let connecting = self.endpoint.connect(hub, WORKER_ALPN);
        let connected = if direct {
            tokio::time::timeout(NO_RELAY_HANDSHAKE_WITHIN, connecting)
                .await
                .map_err(|_| DialError::Dial(format!("no handshake within {NO_RELAY_HANDSHAKE_WITHIN:?}")))?
        } else {
            connecting.await
        };
        connected.map_err(|e| DialError::Dial(e.to_string()))
    }

    /// Dials the hub at `address`'s direct addresses from now on, as the hub's address file gives them, if it names
    /// the key the ticket does, and returns whether that's somewhere else than before. A file that names another key
    /// is [`DialError::OtherHub`], and changes nothing, since the file says only where the hub is: who it is is the
    /// ticket's to say. The relay stays the ticket's.
    pub fn moved_to(&self, address: &HubAddress) -> Result<bool, DialError> {
        let mut hub = self.hub.lock();
        if address.key != hub.id.to_string() {
            return Err(DialError::OtherHub { named: address.key.clone() });
        }
        let now: BTreeSet<SocketAddr> = hub.ip_addrs().copied().collect();
        let given: BTreeSet<SocketAddr> = address.direct.iter().copied().collect();
        if given.is_empty() || given == now {
            return Ok(false);
        }
        let mut moved = EndpointAddr::new(hub.id);
        for direct in given {
            moved = moved.with_ip_addr(direct);
        }
        if let Some(relay) = hub.relay_urls().next() {
            moved = moved.with_relay_url(relay.clone());
        }
        *hub = moved;
        Ok(true)
    }

    /// A connection to the hub that has admitted this worker with `secret`, or with the key it admitted it by before,
    /// and the stream it did so on, which carries the worker protocol from then on.
    pub async fn dial_admitted(&self, secret: &TicketSecret) -> Result<Admitted, DialError> {
        let connection = self.dial().await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| DialError::Dial(e.to_string()))?;
        let admitted = crate::admission::say(&mut send, &mut recv, secret.clone()).await?;
        Ok(Admitted { connection, send, recv, instance_id: admitted.instance_id })
    }

    /// The key the hub knows it by, as iroh writes it.
    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}
