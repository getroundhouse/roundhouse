//! The PR of the checked-out branch, including local changes the remote read cannot see.

#[cfg(test)]
use protocol::model::{OwnPullRequest, QueueState};

#[cfg(test)]
pub(super) mod tests;

mod description;
pub(super) use description::{NAME, call, definition, describe, standing};
