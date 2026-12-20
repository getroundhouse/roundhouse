//! How the hub and the worker send a request to an MCP server over HTTP. One way for both, so the hub's check of a
//! server sends what an agent's call would, and neither sends a server's key anywhere the other wouldn't.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(test)]
mod tests;

mod address;
pub use address::is_private;
mod challenge;
pub use challenge::{Challenge, access_wanted};
mod connecting;
pub use connecting::{CONNECT_WITHIN, Http, Https, http_connector};
mod events;
pub use events::{Events, LONGEST_ANSWER, is_stream};
mod names;
pub use names::Names;
mod redirect;
mod sending;
pub use sending::send;
mod server;
pub use server::{Redirected, Server};
mod tls;
pub use tls::Tls;
#[cfg(any(test, feature = "testing"))]
mod stand_in;
#[cfg(any(test, feature = "testing"))]
pub use stand_in::{Heard, KEY, StandIn};
