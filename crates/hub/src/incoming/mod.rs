//! Both hub endpoints accept workers during recovery. Client and pairing connections wait until the hub is ready.
//! Admission binds an authenticated key to a device or worker instance before its services run.

mod clients;
mod discovery;
mod endpoints;
mod listening;
mod pairing;
mod routing;
mod workers;

#[cfg(test)]
mod client_seven;
#[cfg(test)]
mod dual_client;
#[cfg(test)]
mod model_choices;
#[cfg(test)]
mod nearby;
#[cfg(test)]
mod provider_reads;
#[cfg(test)]
mod raw_control;
#[cfg(test)]
mod terminal_reads;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_reads;

pub use clients::serve_stream;
pub(crate) use clients::{AdmittedClient, ClientAccess};
pub use endpoints::EndpointPorts;
pub(crate) use endpoints::{Endpoint, Endpoints};
pub(crate) use listening::Incoming;
pub(crate) use workers::Dialed;
pub use workers::InMemoryDial;
