//! A resumed CLI can ask about a task started by an older worker.
//! Goes at worker protocol 8: workers on 6 could start these waits.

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
pub(super) use waiting::{cancel, get};
