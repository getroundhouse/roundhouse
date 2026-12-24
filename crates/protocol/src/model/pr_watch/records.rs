use serde::{Deserialize, Serialize};

use super::{PullRequestNumber, PullRequestSelection};
use crate::model::{FollowEnd, PullRequest};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitHubRepository {
    /// Canonical web URL, including the host, which pins a wait if the worktree's remotes later change.
    #[n(1)]
    pub url: String,
    #[n(2)]
    pub name_with_owner: String,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestsSnapshot {
    #[n(1)]
    pub repository: GitHubRepository,
    #[n(2)]
    pub observed_at_ms: i64,
    /// Each with every facet, all read at the same moment.
    #[n(3)]
    pub pull_requests: Vec<PullRequest>,
}

impl PullRequestsSnapshot {
    pub fn get(&self, number: PullRequestNumber) -> Option<&PullRequest> {
        self.pull_requests.iter().find(|pr| pr.number == number)
    }
}

/// When the pull request last had changes requested and last left the queue, as a wait on it started, by GitHub's own
/// timestamps. Only a later request for changes, or a later removal from the queue, ends the wait.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WaitBaseline {
    #[n(1)]
    pub number: PullRequestNumber,
    #[n(2)]
    pub changes_requested_at_ms: Option<i64>,
    #[n(3)]
    pub left_queue_at_ms: Option<i64>,
}

/// While the wait is open the snapshot advances, and ending it freezes the snapshot in the same transaction.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestWatch {
    #[n(1)]
    pub requested: PullRequestSelection,
    #[n(2)]
    pub snapshot: PullRequestsSnapshot,
    #[n(3)]
    pub baseline: Vec<WaitBaseline>,
    #[n(4)]
    pub deadline_at_ms: Option<i64>,
    /// The failed read after the latest successful observation, if any. Neither replaces that observation.
    #[n(5)]
    pub read_error: Option<String>,
    #[n(6)]
    pub last_attempt_at_ms: i64,
    #[n(7)]
    pub affected: Vec<PullRequestNumber>,
}

impl PullRequestWatch {
    /// Those its last read had in its scope, or those it was asked for where it has none, as after an update emptied
    /// what an older hub kept.
    pub fn numbers(&self) -> Vec<PullRequestNumber> {
        if self.snapshot.pull_requests.is_empty() {
            self.requested.numbers().to_vec()
        } else {
            self.snapshot.pull_requests.iter().map(|row| row.number).collect()
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WaitOutcome {
    Reached,
    NeedsAttention,
    TimedOut,
    Unavailable,
    Cancelled,
    #[serde(other)]
    Unknown,
}

/// The immutable terminal result, also returned as structured content by the agent tool.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestWaitResult {
    pub outcome: WaitOutcome,
    pub reason: FollowEnd,
    pub ended_at_ms: i64,
    pub watch: PullRequestWatch,
}
