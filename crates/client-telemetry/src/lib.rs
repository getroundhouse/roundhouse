//! Device delivery of encoded OTLP batches to their original paired hubs.

#![warn(clippy::wildcard_enum_match_arm)]

mod delivery;
mod queue;
mod replay;
#[cfg(test)]
mod tests;

pub use delivery::Delivery;
