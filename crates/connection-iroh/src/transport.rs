use std::time::Duration;

use iroh::endpoint::{IdleTimeout, QuicTransportConfig};
use iroh::{EndpointAddr, EndpointId, RelayConfig, RelayUrl};
use protocol::dialing::HubAddress;

use crate::{Connection, TransportError};

pub fn remote_key(connection: &Connection) -> String {
    connection.remote_id().to_string()
}

/// The hub's identity and direct addresses. A local dial ignores any relay in the address file.
pub fn direct_address(hub: &HubAddress) -> Result<EndpointAddr, TransportError> {
    let id = hub.key.parse::<EndpointId>().map_err(|e| TransportError::Ticket(e.to_string()))?;
    let mut addr = EndpointAddr::new(id);
    for direct in &hub.direct {
        addr = addr.with_ip_addr(*direct);
    }
    Ok(addr)
}

pub fn relay_url(relay: &str) -> Result<RelayUrl, TransportError> {
    relay.parse::<RelayUrl>().map_err(|e| TransportError::Ticket(e.to_string()))
}

/// An `http` relay isn't asked over QUIC which address the endpoint is seen at, since that needs a certificate, which a
/// relay without TLS doesn't have, and the endpoint would wait out every try before it went online.
#[must_use]
pub fn relay_config(url: RelayUrl) -> RelayConfig {
    match url.scheme() {
        "http" => RelayConfig::new(url, None),
        _ => RelayConfig::from(url),
    }
}

/// A dial to a local hub needn't listen on any external interface.
#[must_use]
pub fn loopback_only(hub: &HubAddress) -> bool {
    hub.relay.is_none() && !hub.direct.is_empty() && hub.direct.iter().all(|direct| direct.ip().is_loopback())
}

/// How often a worker that dials with no relay makes sure its connection is still there when nothing else crosses it,
/// at most.
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(1);

/// How a connection with no relay behaves, which a hub that's killed can't end: it's kept alive, and given up on once
/// the hub has said nothing for `idle_within`. It's kept alive at least three times within that, so one late packet
/// doesn't end it.
pub fn no_relay_transport(idle_within: Duration) -> Result<QuicTransportConfig, TransportError> {
    let idle = IdleTimeout::try_from(idle_within).map_err(|e| TransportError::Bind(e.to_string()))?;
    let keep_alive = KEEP_ALIVE_EVERY.min(idle_within / 3);
    Ok(QuicTransportConfig::builder().keep_alive_interval(keep_alive).max_idle_timeout(Some(idle)).build())
}

/// How much of a connection to a hub's public address each side holds, each way, while the other catches up. With every
/// connection full, that has to fit in the memory of the gateway's small machine.
const PUBLIC_WINDOW: u32 = 64 * 1024;

/// How each side of a connection to a hub's public address behaves. The gateway opens one stream, so it lets the hub
/// open none, and the hub lets it open one. Neither can have the other hold more than that stream's bytes.
#[must_use]
pub fn public_address_transport(peer_opens: u8) -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(peer_opens.into())
        .max_concurrent_uni_streams(0u8.into())
        .datagram_receive_buffer_size(None)
        .stream_receive_window(PUBLIC_WINDOW.into())
        .receive_window(PUBLIC_WINDOW.into())
        .send_window(PUBLIC_WINDOW.into())
        .build()
}
