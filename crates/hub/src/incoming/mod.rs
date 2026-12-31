//! Both hub endpoints can listen before the hub's database is open. Workers are accepted during recovery. A listed
//! client hears how the start goes, and makes every other call on the same connection once the hub is ready. Pairing
//! connections, and clients that speak JSON, wait until then.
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
mod early;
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
pub use workers::InMemoryDial;
