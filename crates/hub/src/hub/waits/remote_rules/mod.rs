//! Aggregate waits: one blocker ends the task; success requires every watched PR on its observed revision.

use std::collections::BTreeSet;

use protocol::model::{
    CheckState, MergeState, Mergeability, PrState, PullRequest, PullRequestNumber, PullRequestSelection,
    PullRequestWatch, PullRequestsSnapshot, QueueState, Wait, WaitBaseline, WaitEnd, WaitEnded, WaitUntil,
};
#[cfg(test)]
mod tests;

mod outcomes;
pub(super) use outcomes::{baseline, expire, judge, observe};
