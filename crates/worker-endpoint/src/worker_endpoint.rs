use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use connection_iroh::{TransportError, direct_address, loopback_only, no_relay_transport, relay_url};
use iroh::endpoint::{Connection, PortmapperConfig, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, RelayMode};
use parking_lot::Mutex;
use protocol::dialing::{HubAddress, TicketSecret, WORKER_ALPN};
use protocol::model::InstanceId;
use protocol::worker::v7::WorkerV7;

use crate::DialError;

/// A loopback handshake takes a few milliseconds at most. Without this, a dial to a port the hub has left waits out
/// the connection's silence limit before the worker reads the hub's address file, against the 5 s the next hub waits
/// for it.
const NO_RELAY_HANDSHAKE_WITHIN: Duration = Duration::from_millis(250);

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
    /// the network Windows' firewall would ask whether each build's copy of the program may take connections. Without a
    /// relay, the connection is taken to be gone once it's silent for `silent_within`, as `worker::Timers` says.
    pub async fn bind(
        hub: &HubAddress,
        port: Option<u16>,
        external: Option<SocketAddr>,
        silent_within: Duration,
    ) -> Result<Self, DialError> {
        let mut addr = direct_address(hub)?;
        let relay = hub.relay.as_deref().map(relay_url).transpose()?;
        let on_loopback = port.is_none() && external.is_none() && loopback_only(hub);
        let builder = Endpoint::builder(presets::Minimal);
        let builder = if let Some(relay) = relay {
            addr = addr.with_relay_url(relay.clone());
            builder.relay_mode(RelayMode::Custom(relay.into()))
        } else {
            builder
                .relay_mode(RelayMode::Disabled)
                .portmapper_config(PortmapperConfig::Disabled)
                .transport_config(no_relay_transport(silent_within)?)
        };
        let builder = if on_loopback {
            builder.clear_ip_transports().bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        } else {
            builder.bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port.unwrap_or(0))))
        };
        let mut builder = builder.map_err(|e| TransportError::Bind(e.to_string()))?;
        if let Some(external) = external {
            builder = builder.external_addr(external);
        }
        let endpoint = builder.bind().await.map_err(|e| TransportError::Bind(e.to_string()))?;
        Ok(Self { endpoint, hub: Mutex::new(addr) })
    }

    pub async fn dial(&self) -> Result<Connection, DialError> {
        self.connect(WORKER_ALPN).await
    }

    pub async fn dial_v7(&self) -> Result<Connection, DialError> {
        self.connect(WorkerV7::ALPN).await
    }

    async fn connect(&self, alpn: &'static [u8]) -> Result<Connection, DialError> {
        let hub = self.hub.lock().clone();
        let direct = hub.relay_urls().next().is_none();
        let connecting = self.endpoint.connect(hub, alpn);
        let connected = if direct {
            tokio::time::timeout(NO_RELAY_HANDSHAKE_WITHIN, connecting)
                .await
                .map_err(|_| TransportError::Dial(format!("no handshake within {NO_RELAY_HANDSHAKE_WITHIN:?}")))?
        } else {
            connecting.await
        };
        connected.map_err(|e| TransportError::Dial(e.to_string()).into())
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
        Self::admit(self.dial().await?, secret).await
    }

    /// The first stream carries only ticket admission. Both directions use fresh streams on this connection.
    pub async fn dial_admitted_v7(&self, secret: &TicketSecret) -> Result<(InstanceId, Connection), DialError> {
        let Admitted { instance_id, connection, .. } = Self::admit(self.dial_v7().await?, secret).await?;
        Ok((instance_id, connection))
    }

    async fn admit(connection: Connection, secret: &TicketSecret) -> Result<Admitted, DialError> {
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| TransportError::Dial(e.to_string()))?;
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
