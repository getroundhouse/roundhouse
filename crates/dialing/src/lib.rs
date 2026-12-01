//! How a worker dials its hub over iroh, as `docs/decisions/workers-dial-the-hub.md` says. Neither side publishes its
//! addresses to n0's address lookup, so a worker reaches the hub only at the relay and addresses its ticket names.

#![warn(clippy::wildcard_enum_match_arm)]

pub mod address_file;
mod admission;
pub mod client_list;
mod error;
mod hub_endpoint;
mod key_file;
mod private_file;
mod relays;
mod worker_endpoint;

#[cfg(test)]
mod tests;

pub use error::DialError;
pub use hub_endpoint::{Clients, HubEndpoint, LOOPBACK_PORTS, Ports};
pub use relays::{RelayUrls, Relays, RelaysError};
pub use worker_endpoint::{Admitted, WorkerEndpoint};

pub fn remote_key(connection: &client_endpoint::Connection) -> String {
    connection.remote_id().to_string()
}
