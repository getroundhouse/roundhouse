//! The telemetry database has its own writer and bounded queue. It never holds
//! a lock on the chat store. A receipt means the transaction committed.

mod database;
mod ingest;
mod queue;
mod retention;
#[cfg(test)]
mod tests;

pub(crate) use database::{Collection, Latest, Target};
pub(crate) use ingest::Readings;
pub(crate) use queue::Metrics;
#[cfg(test)]
pub(crate) use tests::memory_batch;
