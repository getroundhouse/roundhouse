use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::Duration;

use connection_iroh::{
    BindSockets, Connection, DialError as IrohDialError, DialOptions, Dialer, EndpointAddr, EndpointSpec, RecvStream,
    RelayMode, SecretKey, SendStream, TransportError, direct_address, loopback_only, no_relay_transport, relay_url,
};
use parking_lot::Mutex;
use protocol::dialing::{HubAddress, TicketSecret, WORKER_ALPN};
use protocol::model::InstanceId;
use protocol::worker::v7::WorkerV7;
use tracing::warn;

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
    dialer: Dialer,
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
        let (relay_mode, transport) = match &relay {
            Some(relay) => {
                addr = addr.with_relay_url(relay.clone());
                (RelayMode::Custom(relay.clone().into()), None)
            }
            None => (RelayMode::Disabled, Some(no_relay_transport(silent_within)?)),
        };
        let sockets = if port.is_none() && external.is_none() && loopback_only(hub) {
            BindSockets::Loopback(0)
        } else {
            BindSockets::Network { port: port.unwrap_or(0), external }
        };
        let spec = EndpointSpec {
            key: SecretKey::generate(),
            sockets,
            relay: relay_mode,
            alpns: Vec::new(),
            transport,
            portmapper: relay.is_some(),
        };
        let dialer = Dialer::bind(spec).await?;
        Ok(Self { dialer, hub: Mutex::new(addr) })
    }

    pub async fn dial(&self) -> Result<Connection, DialError> {
        self.connect(WORKER_ALPN).await
    }

    pub async fn dial_v7(&self) -> Result<Connection, DialError> {
        self.connect(WorkerV7::ALPN).await
    }

    async fn connect(&self, alpn: &'static [u8]) -> Result<Connection, DialError> {
        let hub = self.hub.lock().clone();
        let options = DialOptions {
            silent_within: None,
            within: hub.relay_urls().next().is_none().then_some(NO_RELAY_HANDSHAKE_WITHIN),
        };
        let dialed = self.dialer.dial(hub, &[alpn], options).await.map_err(|error| match error {
            IrohDialError::Bind(bind) => DialError::from(bind),
            IrohDialError::Closed
            | IrohDialError::Stopped(_)
            | IrohDialError::Connect(_)
            | IrohDialError::Connecting(_)
            | IrohDialError::TimedOut(_)
            | IrohDialError::Transport(_) => TransportError::Dial(error.to_string()).into(),
        })?;
        if dialed.rebound {
            warn!(
                name: "worker_endpoint.rebound",
                key = %self.key(),
                "The worker's endpoint stopped, so it bound another with the same key"
            );
        }
        Ok(dialed.connection)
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
        self.dialer.id().to_string()
    }

    pub async fn close(&self) {
        self.dialer.close().await;
    }

    #[cfg(test)]
    pub(crate) fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.dialer.current_endpoint_for_test().map_or_else(Vec::new, |endpoint| endpoint.bound_sockets())
    }

    #[cfg(test)]
    pub(crate) fn is_inner_closed(&self) -> bool {
        self.dialer.is_closed_for_test()
    }

    #[cfg(test)]
    pub(crate) async fn simulate_driver_stop(&self) {
        self.dialer.simulate_driver_stop().await;
    }
}
