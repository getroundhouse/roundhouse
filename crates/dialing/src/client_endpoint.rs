use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl};
use protocol::client::Outcome;
use protocol::dialing::{CLIENT_ALPN, DevicePaired, HubAddress, PAIR_ALPN, PairRequest};

use crate::worker_endpoint::no_relay_transport;
use crate::{ClientKey, DialError, address_file, client_list};

/// Far longer than a loopback handshake needs, and short enough that a client sent to a gone hub by a stale address
/// file finds out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// Long enough to reach a relay and then the hub through it on a slow network, and short enough that a gone hub is found
/// out well before iroh's own idle limit.
const RELAYED_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// Longer than a worker's, since a hub held still, as when its machine sleeps, is no reason to drop a client.
const IDLE_WITHIN: Duration = Duration::from_secs(10);

pub struct ClientEndpoint {
    endpoint: Endpoint,
}

/// A client of a hub on another machine: pairs with it and dials it through the relay its link names.
pub struct PairedEndpoint {
    endpoint: Endpoint,
    hub: EndpointAddr,
    /// As long as through a relay if the hub names one, and otherwise as on loopback, since only a hub with no relay is
    /// dialed directly.
    within: Duration,
}

/// Closes a client's endpoint, which says goodbye to the hub, for a connection that outlives the endpoint's owner.
#[derive(Clone)]
pub struct Closer(Endpoint);

impl Closer {
    pub async fn close(&self) {
        self.0.close().await;
    }
}

pub struct Dialed {
    /// Closes once it's dropped, so it's held as long as the streams are.
    pub connection: Connection,
    pub send: SendStream,
    pub recv: RecvStream,
}

impl ClientEndpoint {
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
        Ok(Self { endpoint })
    }

    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn list_on(&self, list: &Path, name: &str) -> Result<(), DialError> {
        client_list::add(list, &self.key(), name)
    }

    pub async fn dial(&self, address_file: &Path) -> Result<Dialed, DialError> {
        let hub = address_file::read(address_file)?;
        let named = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| named(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        open(connect(&self.endpoint, addr, CLIENT_ALPN, HANDSHAKE_WITHIN).await?).await
    }

    /// What closes this endpoint, once it's no longer in hand.
    pub fn closer(&self) -> Closer {
        Closer(self.endpoint.clone())
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

impl PairedEndpoint {
    /// Binds the endpoint with `key` for dialing the hub `hub` names: through the relay it names, and the direct
    /// addresses, if it names any, as a worker's ticket does. The hub knows this client by the key, as it does a client
    /// on its machine, if the hub lists it, which pairing does. A hub that names no relay and only loopback addresses,
    /// which a test's does, is dialed on loopback.
    pub async fn bind(key: &ClientKey, hub: &HubAddress) -> Result<Self, DialError> {
        let ticket = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| ticket(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        let relay = hub.relay.as_deref().map(str::parse::<RelayUrl>).transpose().map_err(|e| ticket(&e))?;
        let on_loopback =
            relay.is_none() && !hub.direct.is_empty() && hub.direct.iter().all(|direct| direct.ip().is_loopback());
        let within = if relay.is_some() { RELAYED_HANDSHAKE_WITHIN } else { HANDSHAKE_WITHIN };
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
        Ok(Self { endpoint, hub: addr, within })
    }

    /// The public key the hub knows this client by, as iroh writes it.
    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Dials the hub this endpoint was bound for and opens the stream the client protocol runs on. A hub that doesn't
    /// list this client's key refuses it, which is [`DialError::NotListed`].
    pub async fn dial(&self) -> Result<Dialed, DialError> {
        open(connect(&self.endpoint, self.hub.clone(), CLIENT_ALPN, self.within).await?).await
    }

    /// Pairs with the hub this endpoint was bound for, with the code from its pairing link, under `device_name`, and
    /// returns what the hub listed this client as. The hub then admits this key on [`PairedEndpoint::dial`].
    pub async fn pair(&self, request: &PairRequest) -> Result<DevicePaired, DialError> {
        let connection = connect(&self.endpoint, self.hub.clone(), PAIR_ALPN, self.within).await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
        crate::write_frame(&mut send, request).await?;
        let outcome = crate::read_frame::<Outcome<DevicePaired>>(&mut recv).await;
        connection.close(0u32.into(), b"paired");
        match outcome? {
            Outcome::Response(paired) => Ok(paired),
            Outcome::Error(refused) => Err(DialError::Refused(refused.message)),
        }
    }

    /// What closes this endpoint, once it's no longer in hand.
    pub fn closer(&self) -> Closer {
        Closer(self.endpoint.clone())
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

/// Connects to `addr` on `alpn`, within `within`. A hub that refuses the client's key can close the connection before this
/// returns, or just after: both are [`DialError::NotListed`].
async fn connect(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    within: Duration,
) -> Result<Connection, DialError> {
    tokio::time::timeout(within, endpoint.connect(addr, alpn))
        .await
        .map_err(|_| DialError::Dial(format!("no handshake within {within:?}")))?
        .map_err(|e| dial_error(&e))
}

async fn open(connection: Connection) -> Result<Dialed, DialError> {
    let (send, recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
    Ok(Dialed { connection, send, recv })
}

/// [`DialError::NotListed`] if the hub closed the connection because it doesn't list the client's key, wherever in the dial
/// `error` has that as its cause.
fn dial_error(error: &(dyn std::error::Error + 'static)) -> DialError {
    let mut cause = Some(error);
    while let Some(error) = cause {
        if error.downcast_ref::<ConnectionError>().is_some_and(client_list::not_listed) {
            return DialError::NotListed;
        }
        cause = error.source();
    }
    DialError::Dial(error.to_string())
}
