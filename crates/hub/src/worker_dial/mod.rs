//! The hub's end of the connections workers dial, as `protocol::dialing` says: an iroh endpoint on loopback for the
//! workers on the hub's machine, which also takes its clients, and one on the hub's relays for the rest.

#[cfg(test)]
mod tests;

mod admitting;
mod arrivals;
mod dial;

pub(crate) use arrivals::Dialed;
pub use dial::EndpointPorts;
pub(crate) use dial::{Endpoint, WorkerDial};
