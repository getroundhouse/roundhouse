use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode};
use protocol::dialing::CLIENT_ALPN;

use crate::worker_endpoint::no_relay_transport;
use crate::{ClientKey, DialError, address_file, client_list};

/// Far longer than a loopback handshake needs, and short enough that a client sent to a gone hub by a stale address
/// file finds out at once.
const HANDSHAKE_WITHIN: Duration = Duration::from_secs(2);

/// Longer than a worker's, since a hub held still, as when its machine sleeps, is no reason to drop a client.
const IDLE_WITHIN: Duration = Duration::from_secs(10);

pub struct ClientEndpoint {
    endpoint: Endpoint,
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
