use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::Duration;

use connection_iroh::{TransportError, address_file, direct_address, loopback_only, no_relay_transport, relay_url};
use iroh::endpoint::{ConnectOptions, Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, RelayMap, RelayMode};
use protocol::client::Outcome;
use protocol::dialing::{CLIENT_ALPN, ClientProtocol, DevicePaired, HubAddress, PAIR_ALPN, PairRequest};

use crate::error::dial_error;
use crate::searches::Searches;
use crate::{ClientKey, DialError, DiscoveryKey};

/// Far longer than a loopback handshake needs, and short enough that a client sent to a gone hub by a stale address
/// file finds out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// Long enough to reach a relay and then the hub through it on a slow network, and short enough that a gone hub is
/// found out well before iroh's own idle limit.
const RELAYED_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// Longer than a worker's idle limit, since a hub held still, as when its machine sleeps, is no reason to drop a
/// client.
const IDLE_WITHIN: Duration = Duration::from_secs(10);

pub struct ClientEndpoint {
    endpoint: Endpoint,
}

/// What a client pairs with and dials hubs on other machines from, through the relays they name. Every one with the
/// same key is the same endpoint, since a relay passes a key's packets only to the endpoint that last took the key's
/// place there, so a second endpoint would leave the first's connections hearing nothing. It closes once the last that
/// holds it lets go.
pub struct PairedEndpoint(Arc<Endpoint>, Searches);

/// Which paths a [`PairedEndpoint`] takes to its hubs, fixed as it's bound, so every connection that shares it takes
/// the same.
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
type Shared = BTreeMap<String, (Weak<Endpoint>, Searches)>;
static SHARED: tokio::sync::Mutex<Shared> = tokio::sync::Mutex::const_new(BTreeMap::new());

/// Closes a client's endpoint, which says goodbye to its hubs, for a connection that outlives the endpoint's owner. A
/// paired endpoint closes only once nothing else holds it.
#[derive(Clone)]
pub struct Closer(Arc<Endpoint>);

impl Closer {
    pub fn key(&self) -> String {
        self.0.id().to_string()
    }

    /// Goes at client protocol 7. Use the same endpoint and the address captured at negotiation.
    pub async fn companion(&self, hub: &HubAddress) -> Result<Selected, DialError> {
        let protocols = [ClientProtocol::V6.alpn(), ClientProtocol::Admin1.alpn()];
        let connection = dial_paired(&self.0, hub, &protocols, false).await?;
        Selected::on(connection, hub).await
    }

    pub async fn close(self) {
        if let Some(endpoint) = Arc::into_inner(self.0) {
            endpoint.close().await;
        }
    }
}

/// Application dials can recover from a version mismatch. Explicit admin dials skip the application.
#[derive(Clone, Copy)]
pub enum Offer {
    Application,
    /// A caller that takes the JSON streams apart.
    Control,
    Admin,
}

impl Offer {
    fn alpns(self) -> Vec<&'static [u8]> {
        let protocols = match self {
            // Goes at client protocol 7. Keep 6 for a hub that doesn't yet offer 7.
            Self::Application => ClientProtocol::SUPPORTED,
            Self::Control => &[ClientProtocol::V6, ClientProtocol::Admin1, ClientProtocol::Legacy][..],
            Self::Admin => ClientProtocol::ADMIN,
        };
        protocols.iter().map(|protocol| protocol.alpn()).collect()
    }
}

/// A dial and the endpoint that proved its device key. Only that endpoint can produce this pair.
pub struct Negotiated(Selected, Closer);

impl Negotiated {
    pub fn connection(&self) -> &Connection {
        self.0.connection()
    }

    pub fn into_parts(self) -> (Selected, Closer) {
        (self.0, self.1)
    }
}

pub enum Selected {
    Application { connection: Connection, address: HubAddress },
    Client(Dialed),
    Admin(Connection),
}

impl Selected {
    pub fn connection(&self) -> &Connection {
        match self {
            Self::Client(dialed) => &dialed.connection,
            Self::Application { connection, .. } | Self::Admin(connection) => connection,
        }
    }

    async fn on(connection: Connection, address: &HubAddress) -> Result<Self, DialError> {
        match ClientProtocol::selected(connection.alpn()) {
            Some(ClientProtocol::V6 | ClientProtocol::Legacy) => open(connection).await.map(Self::Client),
            Some(ClientProtocol::Admin1) => Ok(Self::Admin(connection)),
            Some(ClientProtocol::V7) => Ok(Self::Application { connection, address: address.clone() }),
            None => Err(TransportError::Dial("unexpected client protocol".into()).into()),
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
            .map_err(|e| TransportError::Bind(e.to_string()))?;
        let endpoint = builder.bind().await.map_err(|e| TransportError::Bind(e.to_string()))?;
        Ok(Self { endpoint })
    }

    pub fn key(&self) -> String {
        self.endpoint.id().to_string()
    }

    /// Open the original, unversioned protocol for a caller that speaks only that wire.
    pub async fn dial(&self, address_file: &Path) -> Result<Dialed, DialError> {
        open(self.connect(&address_file::read(address_file)?, &[CLIENT_ALPN]).await?).await
    }

    pub async fn negotiate(&self, address_file: &Path, offer: Offer) -> Result<Negotiated, DialError> {
        // Pin both connections to this reading. A local dial ignores any relay in the file.
        let mut hub = address_file::read(address_file)?;
        hub.relay = None;
        let selected = Selected::on(self.connect(&hub, &offer.alpns()).await?, &hub).await?;
        Ok(Negotiated(selected, self.closer()))
    }

    async fn connect(&self, hub: &HubAddress, alpns: &[&[u8]]) -> Result<Connection, DialError> {
        let addr = direct_address(hub)?;
        connect(&self.endpoint, addr, alpns, HANDSHAKE_WITHIN, ConnectOptions::new()).await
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
    /// The endpoint with `key`, bound now if nothing holds one, by `route` and with the relay `hub` names as its home.
    /// Those two count only as it binds, so the first to bind it decides them for every connection that shares it. It
    /// reaches any other hub's relay as it dials that hub.
    pub async fn of(key: &ClientKey, route: Route, hub: &HubAddress) -> Result<Self, DialError> {
        let mut shared = SHARED.lock().await;
        shared.retain(|_, (held, _)| held.strong_count() > 0);
        if let Some((held, searches)) = shared.get(&key.public())
            && let Some(endpoint) = held.upgrade()
        {
            return Ok(Self(endpoint, searches.clone()));
        }
        let searches = Searches::default();
        let endpoint = Arc::new(bind(key, route, hub, &searches).await?);
        shared.insert(key.public(), (Arc::downgrade(&endpoint), searches.clone()));
        Ok(Self(endpoint, searches))
    }

    /// Dials `hub` and opens the stream the client protocol runs on. A hub that doesn't list this client's key refuses
    /// it, which is [`DialError::NotListed`].
    pub async fn dial(&self, hub: &HubAddress) -> Result<Dialed, DialError> {
        open(dial_paired(&self.0, hub, &[CLIENT_ALPN], false).await?).await
    }

    pub async fn negotiate(&self, hub: &HubAddress, offer: Offer) -> Result<Negotiated, DialError> {
        self.negotiate_with_discovery(hub, offer, None).await
    }

    pub async fn negotiate_with_discovery(
        &self,
        hub: &HubAddress,
        offer: Offer,
        key: Option<DiscoveryKey>,
    ) -> Result<Negotiated, DialError> {
        let connection = self.connect_with_discovery(hub, &offer.alpns(), key).await?;
        Ok(Negotiated(Selected::on(connection, hub).await?, self.closer()))
    }

    /// The caller starts Client 7 directly on the negotiated wire, with no control stream.
    pub async fn dial_v7(&self, hub: &HubAddress, key: Option<DiscoveryKey>) -> Result<Connection, DialError> {
        self.connect_with_discovery(hub, &[ClientProtocol::V7.alpn()], key).await
    }

    async fn connect_with_discovery(
        &self,
        hub: &HubAddress,
        alpns: &[&[u8]],
        key: Option<DiscoveryKey>,
    ) -> Result<Connection, DialError> {
        let search = if let Some(key) = key.filter(|_| !loopback_only(hub)) {
            Some(self.1.begin(direct_address(hub)?.id, key))
        } else {
            None
        };
        dial_paired(&self.0, hub, alpns, search.is_some()).await
    }

    /// Exercise a single protocol without changing the application's offers or opening a stream.
    #[cfg(feature = "testing")]
    pub async fn dial_protocol(&self, hub: &HubAddress, protocol: ClientProtocol) -> Result<Connection, DialError> {
        dial_paired(&self.0, hub, &[protocol.alpn()], false).await
    }

    /// Pairs with `hub`, with the code from its pairing link, under `device_name`, and returns what the hub listed this
    /// client as. The hub then admits this key on [`PairedEndpoint::dial`].
    pub async fn pair(&self, hub: &HubAddress, request: &PairRequest) -> Result<DevicePaired, DialError> {
        self.pair_with_discovery(hub, request).await.map(|(paired, _)| paired)
    }

    /// As in docs/decisions/nearby-discovery.md, keep the key separately from the saved hub.
    pub async fn pair_with_discovery(
        &self,
        hub: &HubAddress,
        request: &PairRequest,
    ) -> Result<(DevicePaired, Option<DiscoveryKey>), DialError> {
        let connection = dial_paired(&self.0, hub, &[PAIR_ALPN], false).await?;
        let (mut send, mut recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
        connection_iroh::write_frame(&mut send, request).await?;
        let outcome = connection_iroh::read_frame::<Outcome<DevicePaired>>(&mut recv).await;
        let result = match outcome {
            Ok(Outcome::Response(paired)) => {
                // A missing discovery key cannot undo approval. The code has already been consumed.
                let key =
                    if request.discovery && paired.discovery { DiscoveryKey::derive(&connection).ok() } else { None };
                Ok((paired, key))
            }
            Ok(Outcome::Error(refused)) => Err(DialError::Refused(refused.message)),
            Err(error) => Err(error.into()),
        };
        connection.close(0u32.into(), b"paired");
        result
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

/// With the relay `hub` names as the endpoint's home, or none for a hub that names none, which is dialed directly. A
/// hub with no relay and only loopback addresses, such as a test's hub, is dialed only on loopback, as a worker's hub
/// is. So the endpoint listens on no other interface.
async fn bind(key: &ClientKey, route: Route, hub: &HubAddress, searches: &Searches) -> Result<Endpoint, DialError> {
    let home = hub.relay.as_deref().map(relay_url).transpose()?;
    let relays = home.map_or_else(RelayMap::empty, RelayMap::from);
    let builder = Endpoint::builder(presets::Minimal)
        .secret_key(key.secret())
        .relay_mode(RelayMode::Custom(relays))
        .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled);
    let bound = |builder: iroh::endpoint::Builder, at: Ipv4Addr| {
        builder.bind_addr(SocketAddr::from((at, 0))).map_err(|e| TransportError::Bind(e.to_string()))
    };
    let builder = match route {
        Route::Any if loopback_only(hub) => bound(builder.clear_ip_transports(), Ipv4Addr::LOCALHOST)?,
        Route::Any => bound(builder.address_lookup(searches.clone()), Ipv4Addr::UNSPECIFIED)?,
        #[cfg(any(test, feature = "testing"))]
        Route::RelaysOnly => builder.clear_ip_transports(),
    };
    Ok(builder.bind().await.map_err(|e| TransportError::Bind(e.to_string()))?)
}

/// A late DNS-SD answer can arrive after the short deadline used for a known local address.
async fn dial_paired(
    endpoint: &Endpoint,
    hub: &HubAddress,
    alpns: &[&[u8]],
    searching: bool,
) -> Result<Connection, DialError> {
    let addr = direct_address(hub)?;
    let (addr, within, options) = match hub.relay.as_deref() {
        Some(relay) => (addr.with_relay_url(relay_url(relay)?), RELAYED_HANDSHAKE_WITHIN, ConnectOptions::new()),
        None => (
            addr,
            if searching { RELAYED_HANDSHAKE_WITHIN } else { HANDSHAKE_WITHIN },
            ConnectOptions::new().with_transport_config(no_relay_transport(IDLE_WITHIN)?),
        ),
    };
    connect(endpoint, addr, alpns, within, options).await
}

/// Connects to `addr` on one of `alpns`, within `within`. A hub that refuses the client's key can close the connection
/// before this returns, or just after: both are [`DialError::NotListed`].
async fn connect(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    alpns: &[&[u8]],
    within: Duration,
    options: ConnectOptions,
) -> Result<Connection, DialError> {
    let connecting = async {
        let options = options.with_additional_alpns(alpns[1..].iter().map(|alpn| alpn.to_vec()).collect());
        let connecting = endpoint.connect_with_opts(addr, alpns[0], options).await.map_err(|e| dial_error(&e))?;
        connecting.await.map_err(|e| dial_error(&e))
    };
    tokio::time::timeout(within, connecting)
        .await
        .map_err(|_| TransportError::Dial(format!("no handshake within {within:?}")))?
}

async fn open(connection: Connection) -> Result<Dialed, DialError> {
    let (send, recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
    Ok(Dialed { connection, send, recv })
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
