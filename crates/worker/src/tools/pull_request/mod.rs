//! `get_pull_request`, in words that say in full what the app's pull request bar says in a few, and the things an agent
//! gets wrong, such as a queued pull request not being merged yet.

#[cfg(test)]
use protocol::model::{OwnPullRequest, QueueState};

#[cfg(test)]
pub(super) mod tests;

mod description;
pub(super) use description::{NAME, call, definition, describe, standing};
