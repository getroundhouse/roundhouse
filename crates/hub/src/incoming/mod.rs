//! Both hub endpoints accept workers during recovery. Client and pairing connections wait until the hub is ready.
//! Admission binds an authenticated key to a device or worker instance before its services run.

mod clients;
mod endpoints;
mod listening;
mod pairing;
mod routing;
mod workers;

#[cfg(test)]
mod tests;

pub(crate) use clients::AdmittedClient;
pub use clients::serve_stream;
pub use endpoints::EndpointPorts;
pub(crate) use endpoints::{Endpoint, Endpoints};
pub(crate) use listening::Incoming;
pub(crate) use workers::Dialed;
pub use workers::InMemoryDial;
