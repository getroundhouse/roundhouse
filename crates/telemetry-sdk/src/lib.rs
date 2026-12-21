//! Each process starts [`Telemetry`] once. Components use `tracing` for events and OpenTelemetry for spans and metrics.

#![warn(clippy::wildcard_enum_match_arm)]

#[cfg(feature = "hub-export")]
pub mod client;
#[cfg(feature = "hub-export")]
mod hub;
mod json;
mod kept;
mod levels;
mod logs;
mod panics;
mod process;
#[cfg(feature = "hub-export")]
mod received;
mod setup;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;

#[cfg(feature = "hub-export")]
pub use hub::MAX_BATCH_BYTES;
pub use kept::move_aside_if_long;
pub use logs::AlreadyStarted;
pub use process::{ProcessRole, ProcessSample};
#[cfg(feature = "hub-export")]
pub use received::process_samples;
pub use setup::Telemetry;
