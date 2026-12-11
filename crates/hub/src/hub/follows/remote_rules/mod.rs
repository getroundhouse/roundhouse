//! Aggregate follows: one blocker ends the task; success requires every watched PR on its observed revision.

use std::collections::BTreeSet;

use protocol::model::{
    CheckState, Follow, FollowEnd, FollowEnded, FollowUntil, MergeState, Mergeability, PrState, PullRequest,
    PullRequestNumber, PullRequestSelection, PullRequestWatch, PullRequestsSnapshot, QueueState, WaitBaseline,
};
#[cfg(test)]
mod tests;

mod outcomes;
pub(super) use outcomes::{baseline, expire, judge, observe};
