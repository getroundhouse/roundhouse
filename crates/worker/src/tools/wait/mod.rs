//! A wait an older worker's tool started, as an MCP task whose ID is the wait's, so it outlasts the worker, the hub and
//! the agent's process. A worker of this build starts none, since following replaced waiting, but answers a CLI
//! resumed from before that asks after one, from the hub's record, so it hears how its wait ended.
//!
//! Goes at worker protocol 8: with the hub's wait asks, which it answers from.

#[cfg(test)]
use protocol::model::{Follow, FollowEnd, FollowUntil};
#[cfg(test)]
use serde_json::{Value, json};

#[cfg(test)]
pub(super) mod tests;

mod waiting;
mod watched;
#[cfg(test)]
pub(super) use waiting::task;
pub(super) use waiting::{cancel, get, iso};
