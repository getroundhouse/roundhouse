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

const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(1);

/// A killed hub says nothing, so this is how a worker finds it gone, within the 5 s the next hub waits for the last
/// one's workers. iroh's own 30 s is for a path across networks, which can go quiet and come back.
const NO_RELAY_IDLE_WITHIN: Duration = Duration::from_secs(3);

/// A loopback handshake takes a few milliseconds at most. Without this, a dial to a port the hub has left waits out
/// [`NO_RELAY_IDLE_WITHIN`] before the worker reads the hub's address file, against the 5 s the next hub waits for it.
const NO_RELAY_HANDSHAKE_WITHIN: Duration = Duration::from_millis(250);

pub(crate) fn no_relay_transport(idle_within: Duration) -> Result<QuicTransportConfig, DialError> {
    let idle = IdleTimeout::try_from(idle_within).map_err(|e| DialError::Bind(e.to_string()))?;
    Ok(QuicTransportConfig::builder().keep_alive_interval(KEEP_ALIVE_EVERY).max_idle_timeout(Some(idle)).build())
}

pub struct Admitted {
    pub instance_id: InstanceId,
    /// Closes once it's dropped, so it's held as long as the streams are.
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
}

pub struct WorkerEndpoint {
    pub(crate) endpoint: Endpoint,
    hub: Mutex<EndpointAddr>,
}

impl WorkerEndpoint {
    /// Advertises `external` as an address the hub can reach it at directly, such as the host's end of a port forwarded
    /// into a VM. Given neither `port` nor `external`, with a hub only on loopback, it binds only to loopback, since on
    /// the network Windows' firewall would ask whether each build's copy of the program may take connections.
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

    /// Dials `address`'s direct addresses from now on, and returns whether they're new. An address with another key
    /// changes nothing, since who the hub is is the ticket's to say.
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

    /// The hub admits it by `secret`, or by the key it admitted this worker by before.
    pub async fn dial_admitted(&self, secret: &TicketSecret) -> Result<Admitted, DialError> {
        let connection = self.dial().await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| DialError::Dial(e.to_string()))?;
        let admitted = crate::admission::say(&mut send, &mut recv, secret.clone()).await?;
        Ok(Admitted { connection, send, recv, instance_id: admitted.instance_id })
    }

    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}
