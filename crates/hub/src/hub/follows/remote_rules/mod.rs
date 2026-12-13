//! Aggregate follows. One told by its task ends at the first blocker. One told through the queue tells each and goes
//! on. Success requires every watched PR on its observed revision.

use std::collections::BTreeSet;

use protocol::model::{
    CheckState, Follow, FollowEnd, FollowEnded, FollowOf, FollowUntil, MergeState, Mergeability, PrState, PullRequest,
    PullRequestFollow, PullRequestNumber, PullRequestSelection, PullRequestWatch, PullRequestsSnapshot, QueueState,
    WaitBaseline,
};
#[cfg(test)]
mod tests;

mod outcomes;
pub(super) use outcomes::{baseline, judge, observe};

mod told;
pub(super) use told::{already, expired, follow_on, start as start_told, unread};
mod told_problems;
