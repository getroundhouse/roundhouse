//! For a hub that asked the worker to keep running without it, each frame the hub records is kept until the hub says
//! it has recorded it, for the next hub. Deltas aren't kept, but what they've written of each unfinished message is,
//! for a hub that connects partway through.

#[cfg(test)]
use std::sync::Arc;

#[cfg(test)]
use protocol::worker::WorkerFrame;
#[cfg(test)]
use tokio::sync::mpsc;

#[cfg(test)]
mod tests;

mod writing;
pub(crate) use writing::{HubConnection, Outbox, Outgoing};
