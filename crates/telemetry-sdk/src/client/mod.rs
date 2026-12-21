//! Client telemetry. Resolve ownership before the SDK aggregates a reading or a
//! span can outlive its owner. Destination IDs never leave this process.

pub mod decode;
pub mod definitions;
#[cfg(test)]
mod envelope;
mod logs;
mod metrics;
mod routes;
mod service;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
mod traces;
mod wire;

pub(crate) use logs::Logs;
pub use routes::{Exporter, Signal, for_destination};
pub use service::Service;
