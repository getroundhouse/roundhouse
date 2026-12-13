//! The worker dials the hub named by its ticket and presents the secret on its first stream.
//! See `docs/decisions/workers-dial-the-hub.md`.

#![warn(clippy::wildcard_enum_match_arm)]

mod admission;
mod error;
mod worker_endpoint;

#[cfg(test)]
mod tests;

pub use error::DialError;
pub use worker_endpoint::{Admitted, WorkerEndpoint};
