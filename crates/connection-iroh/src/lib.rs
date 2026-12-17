//! Transport shared by all three endpoints. Each endpoint decides who may connect and how to admit them.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod address_file;
mod error;
mod frames;
pub mod nearby;
mod transport;

pub use error::TransportError;
pub use frames::{read_frame, write_frame};
pub use iroh::TransportAddr;
pub use iroh::endpoint::{Connection, Incoming, Path, RecvStream, SendStream};
pub use transport::{direct_address, loopback_only, no_relay_transport, relay_url, remote_key};
