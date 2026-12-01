use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl};
use protocol::client::Outcome;
use protocol::dialing::{CLIENT_ALPN, DevicePaired, HubAddress, PAIR_ALPN, PairRequest};

use crate::worker_endpoint::no_relay_transport;
use crate::{ClientKey, DialError, address_file, client_list};

/// How long a dial to the hub's loopback endpoint has to finish its handshake. On loopback that takes about a
/// millisecond, and a few in a debug build on a busy machine, so this is far longer than it needs, and short enough
/// that a client told by a stale address file of a hub that has gone finds that out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// How long a dial to a hub on another machine has to finish its handshake through a relay, which first reaches the
/// relay and then the hub through it, and so takes a second or two on a slow network. Without a limit, a hub that has
/// gone would be found out only once the connection had been idle as long as iroh allows, so the app would say it's
/// offline that much later.
const RELAYED_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// How long a client's connection goes without a word from the hub before the client takes it for gone. A worker gives
/// up after three seconds, since the hub that replaces its hub waits only five for it, but a hub that's held still for a
/// while, as when its machine sleeps, is no reason to drop a client, which the socket never did. The client's app
/// connects again when it does. So this is longer, and only a hub that was killed is found out as late.
const IDLE_WITHIN: Duration = Duration::from_secs(10);

/// A client on the hub's machine, which dials the hub's loopback endpoint with a key of its own, which the hub
/// admits it by if it's on the hub's list of clients, as `docs/decisions/clients-dial-the-hub.md` says. It binds
/// only to loopback and reaches no relay, so it never needs the internet.
pub struct ClientEndpoint {
    endpoint: Endpoint,
    /// Where it dials a hub that isn't on its machine, which it was bound for.
    hub: Option<EndpointAddr>,
}

/// A connection to the hub, and the one stream that carries the client protocol on it, as the socket does.
pub struct Dialed {
    /// Held as long as the streams are, since the connection closes once it's dropped.
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
}

impl ClientEndpoint {
    /// Binds the endpoint with `key`, which the hub knows this client by if it's on its list.
    pub async fn bind(key: &ClientKey) -> Result<Self, DialError> {
        let builder = Endpoint::builder(presets::Minimal)
            .secret_key(key.secret())
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
            .transport_config(no_relay_transport(IDLE_WITHIN)?)
            .clear_ip_transports()
            .bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
            .map_err(|e| DialError::Bind(e.to_string()))?;
        let endpoint = builder.bind().await.map_err(|e| DialError::Bind(e.to_string()))?;
        Ok(Self { endpoint, hub: None })
    }

    /// Binds the endpoint with `key` for dialing the hub `hub` names, which isn't on this machine: through the relay it
    /// names, and the direct addresses, if it names any, as a worker's ticket does. The hub knows this client by the
    /// key, as it does a client on its machine, if the hub lists it, which pairing does. A hub that names no relay and
    /// only loopback addresses, which a test's does, is dialed on loopback.
    pub async fn bind_for(key: &ClientKey, hub: &HubAddress) -> Result<Self, DialError> {
        let ticket = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| ticket(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        let relay = hub.relay.as_deref().map(str::parse::<RelayUrl>).transpose().map_err(|e| ticket(&e))?;
        let on_loopback =
            relay.is_none() && !hub.direct.is_empty() && hub.direct.iter().all(|direct| direct.ip().is_loopback());
        let builder = Endpoint::builder(presets::Minimal).secret_key(key.secret());
        let builder = if let Some(relay) = relay {
            addr = addr.with_relay_url(relay.clone());
            builder.relay_mode(RelayMode::Custom(relay.into()))
        } else {
            builder.relay_mode(RelayMode::Disabled).transport_config(no_relay_transport(IDLE_WITHIN)?)
        };
        let builder = builder.portmapper_config(iroh::endpoint::PortmapperConfig::Disabled);
        let builder = if on_loopback {
            builder.clear_ip_transports().bind_addr(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))
        } else {
            builder.bind_addr(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)))
        };
        let endpoint = builder
            .map_err(|e| DialError::Bind(e.to_string()))?
            .bind()
            .await
            .map_err(|e| DialError::Bind(e.to_string()))?;
        Ok(Self { endpoint, hub: Some(addr) })
    }

    /// The public key the hub knows this client by, as iroh writes it.
    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Puts this client's key, under `name`, on the list of clients at `list`, which the hub admits those on.
    pub fn list_on(&self, list: &Path, name: &str) -> Result<(), DialError> {
        client_list::add(list, &self.key(), name)
    }

    /// Dials the hub where the address file at `address_file` says it is now, which it reads each time, so a hub that
    /// came back on another port is found, and opens the stream the client protocol runs on.
    pub async fn dial(&self, address_file: &Path) -> Result<Dialed, DialError> {
        let hub = address_file::read(address_file)?;
        let named = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| named(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        let connection = self.connect(addr, CLIENT_ALPN, HANDSHAKE_WITHIN).await?;
        Self::open(connection).await
    }

    /// Dials the hub this endpoint was bound for, as [`ClientEndpoint::bind_for`] says, and opens the stream the client
    /// protocol runs on. A hub that doesn't list this client's key refuses it in the handshake, which is an error here.
    pub async fn dial_hub(&self) -> Result<Dialed, DialError> {
        let (hub, within) = self.paired_hub()?;
        let connection = self.connect(hub, CLIENT_ALPN, within).await?;
        Self::open(connection).await
    }

    /// Pairs with the hub this endpoint was bound for, with the code from its pairing link, under `device_name`, and
    /// returns what the hub listed this client as. The hub then admits this key on [`ClientEndpoint::dial_hub`].
    pub async fn pair(&self, request: &PairRequest) -> Result<DevicePaired, DialError> {
        let (hub, within) = self.paired_hub()?;
        let connection = self.connect(hub, PAIR_ALPN, within).await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| DialError::Dial(e.to_string()))?;
        crate::write_frame(&mut send, request).await?;
        let outcome = crate::read_frame::<Outcome<DevicePaired>>(&mut recv).await;
        connection.close(0u32.into(), b"paired");
        match outcome? {
            Outcome::Response(paired) => Ok(paired),
            Outcome::Error(refused) => Err(DialError::Refused(refused.message)),
        }
    }

    /// The hub this endpoint was bound for, and how long a dial to it has to finish its handshake: as long as through
    /// a relay, if it names one, and otherwise as long as on loopback, since only a hub with no relay is dialed
    /// directly, on its own network.
    fn paired_hub(&self) -> Result<(EndpointAddr, Duration), DialError> {
        let hub = self
            .hub
            .clone()
            .ok_or_else(|| DialError::Dial("this endpoint was bound for the hub on its machine".into()))?;
        let within = if hub.relay_urls().next().is_some() { RELAYED_HANDSHAKE_WITHIN } else { HANDSHAKE_WITHIN };
        Ok((hub, within))
    }

    async fn connect(&self, addr: EndpointAddr, alpn: &[u8], within: Duration) -> Result<Connection, DialError> {
        tokio::time::timeout(within, self.endpoint.connect(addr, alpn))
            .await
            .map_err(|_| DialError::Dial(format!("no handshake within {within:?}")))?
            .map_err(|e| DialError::Dial(e.to_string()))
    }

    async fn open(connection: Connection) -> Result<Dialed, DialError> {
        let (send, recv) = connection.open_bi().await.map_err(|e| DialError::Dial(e.to_string()))?;
        Ok(Dialed { connection, send, recv })
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}
