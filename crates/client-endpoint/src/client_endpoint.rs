use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Duration;

use iroh::endpoint::{ConnectOptions, Connection, ConnectionError, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMap, RelayMode, RelayUrl};
use protocol::client::Outcome;
use protocol::dialing::{CLIENT_ALPN, DevicePaired, HubAddress, PAIR_ALPN, PairRequest};

use crate::{ClientKey, DialError, address_file, no_relay_transport, not_listed};

/// Far longer than a loopback handshake needs, and short enough that a client sent to a gone hub by a stale address
/// file finds out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// Long enough to reach a relay and then the hub through it on a slow network, and short enough that a gone hub is found
/// out well before iroh's own idle limit.
const RELAYED_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// Longer than a worker's idle limit, since a hub held still, as when its machine sleeps, is no reason to drop a
/// client.
const IDLE_WITHIN: Duration = Duration::from_secs(10);

pub struct ClientEndpoint {
    endpoint: Endpoint,
}

/// What a client pairs with and dials hubs on other machines from, through the relays they name. Every one with the same key
/// is the same endpoint, since a relay passes a key's packets only to the endpoint that last took the key's place there, so
/// a second endpoint would leave the first's connections hearing nothing. It closes once the last that holds it lets go.
pub struct PairedEndpoint(Arc<Endpoint>);

/// Which paths a [`PairedEndpoint`] takes to its hubs, fixed as it's bound, so every connection that shares it takes the
/// same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// Through the hub's relay, and directly once iroh finds a way.
    Any,
    /// Only through relays, as a phone behind a strict NAT does. A test's client and hub share a machine, so one that
    /// takes any path goes direct at once and never uses the relay.
    #[cfg(any(test, feature = "testing"))]
    RelaysOnly,
}

/// Each key's [`PairedEndpoint`], while anything holds it.
static SHARED: tokio::sync::Mutex<BTreeMap<String, Weak<Endpoint>>> = tokio::sync::Mutex::const_new(BTreeMap::new());

/// Closes a client's endpoint, which says goodbye to its hubs, for a connection that outlives the endpoint's owner. A
/// paired endpoint closes only once nothing else holds it.
pub struct Closer(Arc<Endpoint>);

impl Closer {
    pub async fn close(self) {
        if let Some(endpoint) = Arc::into_inner(self.0) {
            endpoint.close().await;
        }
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

    /// Reads the address file each time, so a hub that came back on another port is found.
    pub async fn dial(&self, address_file: &Path) -> Result<Dialed, DialError> {
        let hub = address_file::read(address_file)?;
        let named = |e: &dyn std::fmt::Display| DialError::Ticket(e.to_string());
        let id: EndpointId = hub.key.parse().map_err(|e| named(&e))?;
        let mut addr = EndpointAddr::new(id);
        for direct in &hub.direct {
            addr = addr.with_ip_addr(*direct);
        }
        open(connect(&self.endpoint, addr, CLIENT_ALPN, HANDSHAKE_WITHIN, ConnectOptions::new()).await?).await
    }

    /// What closes this endpoint, once it's no longer in hand.
    pub fn closer(&self) -> Closer {
        Closer(Arc::new(self.endpoint.clone()))
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}

impl PairedEndpoint {
    /// The endpoint with `key`, bound now if nothing holds one, by `route` and with the relay `hub` names as its home. Those
    /// two count only as it binds, so the first to bind it decides them for every connection that shares it. It reaches
    /// any other hub's relay as it dials that hub.
    pub async fn of(key: &ClientKey, route: Route, hub: &HubAddress) -> Result<Self, DialError> {
        let mut shared = SHARED.lock().await;
        shared.retain(|_, held| held.strong_count() > 0);
        if let Some(endpoint) = shared.get(&key.public()).and_then(Weak::upgrade) {
            return Ok(Self(endpoint));
        }
        let endpoint = Arc::new(bind(key, route, hub).await?);
        shared.insert(key.public(), Arc::downgrade(&endpoint));
        Ok(Self(endpoint))
    }

    /// Dials `hub` and opens the stream the client protocol runs on. A hub that doesn't list this client's key refuses it,
    /// which is [`DialError::NotListed`].
    pub async fn dial(&self, hub: &HubAddress) -> Result<Dialed, DialError> {
        open(dial_paired(&self.0, hub, CLIENT_ALPN).await?).await
    }

    /// Pairs with `hub`, with the code from its pairing link, under `device_name`, and returns what the hub listed this
    /// client as. The hub then admits this key on [`PairedEndpoint::dial`].
    pub async fn pair(&self, hub: &HubAddress, request: &PairRequest) -> Result<DevicePaired, DialError> {
        let connection = dial_paired(&self.0, hub, PAIR_ALPN).await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
        crate::write_frame(&mut send, request).await?;
        let outcome = crate::read_frame::<Outcome<DevicePaired>>(&mut recv).await;
        connection.close(0u32.into(), b"paired");
        match outcome? {
            Outcome::Response(paired) => Ok(paired),
            Outcome::Error(refused) => Err(DialError::Refused(refused.message)),
        }
    }

    /// Connects to `hub` to pair, as [`PairedEndpoint::pair`] does, and says nothing on it, as a device that never says
    /// its code would.
    #[cfg(any(test, feature = "testing"))]
    pub async fn connect_to_pair(&self, hub: &HubAddress) -> Result<Connection, DialError> {
        dial_paired(&self.0, hub, PAIR_ALPN).await
    }

    /// What closes this endpoint once nothing else holds it, for a connection that outlives this.
    pub fn closer(&self) -> Closer {
        Closer(self.0.clone())
    }

    /// Closes the endpoint if nothing else holds it.
    pub async fn let_go(self) {
        Closer(self.0).close().await;
    }
}

/// With the relay `hub` names as the endpoint's home, or none for a hub that names none, which is dialed directly. A hub
/// with no relay and only loopback addresses, such as a test's hub, is dialed only on loopback, as a worker's hub is.
/// So the endpoint listens on no other interface.
async fn bind(key: &ClientKey, route: Route, hub: &HubAddress) -> Result<Endpoint, DialError> {
    let on_loopback =
        hub.relay.is_none() && !hub.direct.is_empty() && hub.direct.iter().all(|direct| direct.ip().is_loopback());
    let home = hub.relay.as_deref().map(relay_url).transpose()?;
    let relays = home.map_or_else(RelayMap::empty, RelayMap::from);
    let builder = Endpoint::builder(presets::Minimal)
        .secret_key(key.secret())
        .relay_mode(RelayMode::Custom(relays))
        .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled);
    let bound = |builder: iroh::endpoint::Builder, at: Ipv4Addr| {
        builder.bind_addr(SocketAddr::from((at, 0))).map_err(|e| DialError::Bind(e.to_string()))
    };
    let builder = match route {
        Route::Any if on_loopback => bound(builder.clear_ip_transports(), Ipv4Addr::LOCALHOST)?,
        Route::Any => bound(builder, Ipv4Addr::UNSPECIFIED)?,
        #[cfg(any(test, feature = "testing"))]
        Route::RelaysOnly => builder.clear_ip_transports(),
    };
    builder.bind().await.map_err(|e| DialError::Bind(e.to_string()))
}

/// Through the relay `hub` names, and the direct addresses, if it names any, as a worker's ticket does. Only a hub with
/// no relay is dialed directly, so it gets as long as one on loopback, and is kept alive as a worker with no relay is.
async fn dial_paired(endpoint: &Endpoint, hub: &HubAddress, alpn: &[u8]) -> Result<Connection, DialError> {
    let id: EndpointId = hub.key.parse().map_err(|e| DialError::Ticket(format!("{e}")))?;
    let mut addr = EndpointAddr::new(id);
    for direct in &hub.direct {
        addr = addr.with_ip_addr(*direct);
    }
    let (addr, within, options) = match hub.relay.as_deref() {
        Some(relay) => (addr.with_relay_url(relay_url(relay)?), RELAYED_HANDSHAKE_WITHIN, ConnectOptions::new()),
        None => (addr, HANDSHAKE_WITHIN, ConnectOptions::new().with_transport_config(no_relay_transport(IDLE_WITHIN)?)),
    };
    connect(endpoint, addr, alpn, within, options).await
}

fn relay_url(relay: &str) -> Result<RelayUrl, DialError> {
    relay.parse().map_err(|e| DialError::Ticket(format!("{e}")))
}

/// Connects to `addr` on `alpn`, within `within`. A hub that refuses the client's key can close the connection before this
/// returns, or just after: both are [`DialError::NotListed`].
async fn connect(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpn: &[u8],
    within: Duration,
    options: ConnectOptions,
) -> Result<Connection, DialError> {
    let connecting = async {
        let connecting = endpoint.connect_with_opts(addr, alpn, options).await.map_err(|e| dial_error(&e))?;
        connecting.await.map_err(|e| dial_error(&e))
    };
    tokio::time::timeout(within, connecting)
        .await
        .map_err(|_| DialError::Dial(format!("no handshake within {within:?}")))?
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
        if error.downcast_ref::<ConnectionError>().is_some_and(not_listed) {
            return DialError::NotListed;
        }
        cause = error.source();
    }
    DialError::Dial(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hub with no relay, which binding for asks nothing of.
    fn a_hub() -> HubAddress {
        let key = iroh::SecretKey::generate().public().to_string();
        HubAddress { key, relay: None, direct: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 9))] }
    }

    #[tokio::test]
    async fn a_key_has_one_endpoint_while_anything_holds_it_and_a_new_one_after() {
        let key = ClientKey::make();
        let first = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        let again = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        let another_key = PairedEndpoint::of(&ClientKey::make(), Route::Any, &a_hub()).await.unwrap();
        let (endpoint, connection) = ((*first.0).clone(), first.closer());

        assert!(Arc::ptr_eq(&first.0, &again.0));
        assert!(!Arc::ptr_eq(&first.0, &another_key.0));
        first.let_go().await;
        again.let_go().await;
        assert!(!endpoint.is_closed(), "closed under a connection that holds it");
        connection.close().await;
        assert!(endpoint.is_closed(), "left open once nothing held it");
        let next = PairedEndpoint::of(&key, Route::Any, &a_hub()).await.unwrap();
        assert!(!next.0.is_closed());

        next.let_go().await;
        another_key.let_go().await;
    }
}
