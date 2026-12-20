//! Each process starts [`Telemetry`] once. Components use `tracing` for events and OpenTelemetry for spans and metrics.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(feature = "local-export")]
mod export;
#[cfg(feature = "hub-export")]
mod hub;
mod json;
mod kept;
mod levels;
mod logs;
#[cfg(feature = "local-export")]
mod metrics;
mod panics;
mod rate;
#[cfg(feature = "hub-export")]
mod received;
mod resident;
mod setup;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
#[cfg(feature = "local-export")]
mod traces;

#[cfg(feature = "local-export")]
pub use export::flush;
pub use kept::move_aside_if_long;
pub use logs::AlreadyStarted;
pub use rate::{MAX_METRIC_BYTES, MetricRate};
#[cfg(feature = "hub-export")]
pub use received::{ProcessIdentity, memory_processes};
pub use resident::AgentMemory;
pub use setup::Telemetry;
