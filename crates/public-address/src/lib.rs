//! What the gateway and a hub agree on about the hub's public address, `<service>.<hub>.<domain>`. It does no I/O.

#![warn(clippy::wildcard_enum_match_arm)]

mod hub_name;
mod record;

pub use hub_name::{HubName, NotAHubName};
pub use record::{iroh_key, record_name};

/// The gateway dials a hub with this and opens one stream, which carries one client's bytes as they came. The client's
/// TLS handshake is first, and TLS ends at the hub. The gateway closes the connection, since a hub that did could cut
/// off the end of its answer.
pub const ALPN: &[u8] = b"roundhouse/public/0";
