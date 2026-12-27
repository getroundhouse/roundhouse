use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use connection_iroh::{
    BindSockets, Companion as IrohCompanion, Connection, DialOptions, Dialed as IrohDialed, Dialer, EndpointAddr,
    EndpointSpec, RecvStream, RelayMode, SendStream, TransportError, address_file, direct_address, no_relay_transport,
    relay_url,
};
use protocol::dialing::{CLIENT_ALPN, ClientProtocol, HubAddress};

use crate::error::{dial_error, iroh_dial_error};
use crate::{ClientKey, DialError};

/// Far longer than a loopback handshake needs, and short enough that a client sent to a gone hub by a stale address
/// file finds out at once.
pub(super) const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// Long enough to reach a relay and then the hub through it on a slow network, and short enough that a gone hub is
/// found out well before iroh's own idle limit.
pub(super) const RELAYED_HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// Longer than a worker's idle limit, since a hub held still, as when its machine sleeps, is no reason to drop a
/// client.
pub(super) const IDLE_WITHIN: Duration = Duration::from_secs(10);

pub struct ClientEndpoint {
    dialer: Arc<Dialer>,
}

/// Closes a client's endpoint, which says goodbye to its hubs, for a connection that outlives the endpoint's owner. A
/// paired endpoint closes only once nothing else holds it.
#[derive(Clone)]
pub struct Closer(Arc<Dialer>);

impl Closer {
    pub(super) fn new(dialer: Arc<Dialer>) -> Self {
        Self(dialer)
    }

    pub fn key(&self) -> String {
        self.0.id().to_string()
    }

    pub async fn close(self) {
        if let Some(dialer) = Arc::into_inner(self.0) {
            dialer.close().await;
        }
    }

    #[cfg(test)]
    pub(super) fn is_closed_for_test(&self) -> bool {
        self.0.is_closed_for_test()
    }
}

/// Single-use JSON companion dialer pinned to the negotiated application connection's endpoint and peer.
pub struct Companion {
    dialer: IrohCompanion,
    options: DialOptions,
}

impl Companion {
    /// Open the JSON companion on the exact same endpoint and peer address captured at negotiation.
    pub async fn dial(self) -> Result<Dialed, DialError> {
        let connection = self.dialer.dial(ClientProtocol::V6.alpn(), self.options).await.map_err(iroh_dial_error)?;
        open(connection).await
    }
}

#[derive(Clone, Copy)]
pub enum Offer {
    Application,
    /// A caller that takes the JSON streams apart.
    Control,
}

impl Offer {
    pub(super) fn alpns(self) -> Vec<&'static [u8]> {
        let protocols = match self {
            Self::Application => &[ClientProtocol::V7][..],
            Self::Control => &[ClientProtocol::V6, ClientProtocol::Legacy][..],
        };
        protocols.iter().map(|protocol| protocol.alpn()).collect()
    }
}

/// A dial and the endpoint that proved its device key. Only that endpoint can produce this pair.
pub struct Negotiated(pub(super) Selected, pub(super) Closer);

impl Negotiated {
    pub fn connection(&self) -> &Connection {
        self.0.connection()
    }

    pub fn into_parts(self) -> (Selected, Closer) {
        (self.0, self.1)
    }
}

pub enum Selected {
    Application { connection: Connection, companion: Companion },
    Client(Dialed),
}

impl Selected {
    pub fn connection(&self) -> &Connection {
        match self {
            Self::Client(dialed) => &dialed.connection,
            Self::Application { connection, .. } => connection,
        }
    }

    pub(super) async fn on(dialed: IrohDialed, companion_options: DialOptions) -> Result<Self, DialError> {
        match ClientProtocol::selected(dialed.connection.alpn()) {
            Some(ClientProtocol::V6 | ClientProtocol::Legacy) => open(dialed.connection).await.map(Self::Client),
            Some(ClientProtocol::V7) => Ok(Self::Application {
                connection: dialed.connection,
                companion: Companion { dialer: dialed.companion, options: companion_options },
            }),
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
        let dialer = Dialer::bind(EndpointSpec {
            key: key.secret(),
            sockets: BindSockets::Loopback(0),
            relay: RelayMode::Disabled,
            alpns: Vec::new(),
            transport: Some(no_relay_transport(IDLE_WITHIN)?),
            portmapper: false,
        })
        .await?;
        Ok(Self { dialer: Arc::new(dialer) })
    }

    pub fn key(&self) -> String {
        self.dialer.id().to_string()
    }

    /// Open the original, unversioned protocol for a caller that speaks only that wire.
    pub async fn dial(&self, address_file: &Path) -> Result<Dialed, DialError> {
        open(self.connect(&address_file::read(address_file)?, &[CLIENT_ALPN]).await?.connection).await
    }

    pub async fn negotiate(&self, address_file: &Path, offer: Offer) -> Result<Negotiated, DialError> {
        // Pin both connections to this reading. A local dial ignores any relay in the file.
        let mut hub = address_file::read(address_file)?;
        hub.relay = None;
        let dialed = self.connect(&hub, &offer.alpns()).await?;
        let companion_options = DialOptions { silent_within: None, within: Some(HANDSHAKE_WITHIN) };
        let selected = Selected::on(dialed, companion_options).await?;
        Ok(Negotiated(selected, self.closer()))
    }

    async fn connect(&self, hub: &HubAddress, alpns: &[&[u8]]) -> Result<IrohDialed, DialError> {
        let addr = direct_address(hub)?;
        let options = DialOptions { silent_within: None, within: Some(HANDSHAKE_WITHIN) };
        self.dialer.dial(addr, alpns, options).await.map_err(iroh_dial_error)
    }

    /// What closes this endpoint, once it's no longer in hand.
    pub fn closer(&self) -> Closer {
        Closer::new(self.dialer.clone())
    }

    pub async fn close(self) {
        self.dialer.close().await;
    }
}

/// A late DNS-SD answer can arrive after the short deadline used for a known local address.
pub(super) fn hub_dial_target(hub: &HubAddress, searching: bool) -> Result<(EndpointAddr, DialOptions), DialError> {
    let addr = direct_address(hub)?;
    match hub.relay.as_deref() {
        Some(relay) => Ok((
            addr.with_relay_url(relay_url(relay)?),
            DialOptions { silent_within: None, within: Some(RELAYED_HANDSHAKE_WITHIN) },
        )),
        None => Ok((
            addr,
            DialOptions {
                silent_within: Some(IDLE_WITHIN),
                within: Some(if searching { RELAYED_HANDSHAKE_WITHIN } else { HANDSHAKE_WITHIN }),
            },
        )),
    }
}

pub(super) async fn open(connection: Connection) -> Result<Dialed, DialError> {
    let (send, recv) = connection.open_bi().await.map_err(|e| dial_error(&e))?;
    Ok(Dialed { connection, send, recv })
}
