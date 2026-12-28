//! A resumed CLI can still ask about a wait that an older Roundhouse started as a task.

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
