//! Client telemetry. Resolve ownership before the SDK aggregates a reading or a
//! span can outlive its recording. Destination IDs never leave this process.

mod logs;
mod metrics;
mod routes;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
mod traces;
mod wire;

pub use logs::approved_logs;
pub(crate) use logs::{Logs, export_log, keep_local};
pub use metrics::approved_metrics;
pub use routes::{Exporter, Signal, for_destination};
pub use traces::approved_traces;
