//! What a hub, the gateway and the certificate function agree on about the hub's public address, `<hub>.<domain>`, and
//! its services', `<service>.<hub>.<domain>`. It does no I/O.

#![warn(clippy::wildcard_enum_match_arm)]

mod answer;
pub mod base64_text;
mod hub_name;
mod name_key;
mod record;
mod request;

pub use answer::{Answer, Refusal};
pub use hub_name::{HubName, NotAHubName};
pub use name_key::{NameKey, NameKeyFailed, PublicNameKey};
pub use record::{iroh_key, record_name, record_text};
pub use request::{Address, AddressRequest, CLOCKS_APART_MS, CertificateRequest, SignedRequest, SigningFailed};

/// The gateway dials a hub with this and opens one stream, which carries one client's bytes as they came. The client's
/// TLS handshake is first, and TLS ends at the hub. The gateway closes the connection, since a hub that did could cut
/// off the end of its answer.
pub const ALPN: &[u8] = b"roundhouse/public/0";
