//! The telemetry database has its own writer and bounded queue. It never holds
//! a lock on the chat store. A receipt means the transaction committed.

#![warn(clippy::wildcard_enum_match_arm)]

mod admission;
mod catalog;
mod client;
#[cfg(test)]
mod client_tests;
mod columns;
mod database;
mod ingest;
mod observations;
mod points;
mod query;
mod queue;
mod retention;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use database::{Collection, Latest, Location, Target};
pub use ingest::Readings;
pub use query::{QueryError, ReadKind};
pub use queue::Store;
