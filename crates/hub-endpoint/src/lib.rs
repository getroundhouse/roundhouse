//! A hub listens for clients and workers. Only the hub writes its endpoint key and local address.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod address_file;
mod announcements;
pub mod client_list;
pub mod discovery;
mod error;
mod hub_endpoint;
mod key_file;
mod private_file;
mod relays;

#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;

pub use error::EndpointError;
pub use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Ports};
pub use relays::{RelayUrls, Relays, RelaysError};
