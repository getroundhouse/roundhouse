//! Transport shared by all three endpoints. Keeps `iroh::Endpoint` private so every owner binds through a
//! role-specific type that enforces terminal-stop recovery.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod address_file;
mod dialer;
#[cfg(test)]
mod dialer_tests;
mod endpoint;
#[cfg(test)]
mod endpoint_tests;
mod error;
mod frames;
mod listener;
#[cfg(test)]
mod listener_tests;
pub mod nearby;
#[cfg(feature = "test-relay")]
mod test_relay;
mod transport;

pub use dialer::{Companion, Dialed, Dialer};
pub use endpoint::{BindSockets, DialError, DialOptions, Endpoint, EndpointSpec};
pub use error::TransportError;
pub use frames::{read_frame, write_frame};
pub use iroh::address_lookup::{self, AddressLookup};
pub use iroh::endpoint::{
    AfterHandshakeOutcome, Connection, ConnectionError, EndpointClosed, EndpointHooks, Incoming, Path,
    QuicTransportConfig, RecvStream, SendStream, TransportErrorCode, VarInt,
};
pub use iroh::{
    EndpointAddr, EndpointId, RelayConfig, RelayMap, RelayMode, RelayUrl, RelayUrlParseError, SecretKey, TransportAddr,
    Watcher, dns,
};
pub use listener::{BindEndpoint, EndpointBinder, LiveEndpoint, OnListenerRebound, RecoveringListener};
#[cfg(feature = "test-relay")]
pub use test_relay::TestRelay;
pub use transport::{
    direct_address, loopback_only, no_relay_transport, public_address_transport, relay_config, relay_url, remote_key,
};
