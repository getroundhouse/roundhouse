use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use protocol::dialing::CLIENT_ALPN;

use crate::worker_endpoint::no_relay_transport;
use crate::{ClientKey, DialError, address_file, client_list};

/// How long a dial to the hub's loopback endpoint has to finish its handshake. On loopback that takes about a
/// millisecond, and a few in a debug build on a busy machine, so this is far longer than it needs, and short enough
/// that a client told by a stale address file of a hub that has gone finds that out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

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
        Ok(Self { endpoint })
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
        let connecting = self.endpoint.connect(addr, CLIENT_ALPN);
        let connection = tokio::time::timeout(HANDSHAKE_WITHIN, connecting)
            .await
            .map_err(|_| DialError::Dial(format!("no handshake within {HANDSHAKE_WITHIN:?}")))?
            .map_err(|e| DialError::Dial(e.to_string()))?;
        let (send, recv) = connection.open_bi().await.map_err(|e| DialError::Dial(e.to_string()))?;
        Ok(Dialed { connection, send, recv })
    }

    pub async fn close(&self) {
        self.endpoint.close().await;
    }
}
