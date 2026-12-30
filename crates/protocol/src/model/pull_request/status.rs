use serde::{Deserialize, Deserializer, Serialize};

use super::facets::PullRequest;

/// What the hub found the last time it looked for a branch's pull request.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct PullRequestFound {
    pub pull_request: Option<OwnPullRequest>,
}

impl PullRequestFound {
    pub fn says_the_same(&self, other: &PullRequestFound) -> bool {
        match (&self.pull_request, &other.pull_request) {
            (Some(one), Some(other)) => one.local == other.local && one.pull_request.says_the_same(&other.pull_request),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnPullRequest {
    pub pull_request: PullRequest,
    pub local: Local,
}

/// A field that's there reads as `Some` even when it's `null`, which says "looked, and there's none", where a missing
/// one says "hasn't looked". So `None` is written by leaving the field out, not as `null`.
pub(crate) fn deserialize_looked<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// GitHub's `state`.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrState {
    #[n(1)]
    Open,
    #[n(2)]
    Closed,
    #[n(3)]
    Merged,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

/// GitHub's `mergeStateStatus`.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MergeState {
    /// Behind its base, which the repository needs it to be up to date with.
    #[n(1)]
    Behind,
    /// Held back by the repository's rules, such as a required review or check.
    #[n(2)]
    Blocked,
    #[n(3)]
    Clean,
    /// Conflicts with its base.
    #[n(4)]
    Dirty,
    #[n(5)]
    Draft,
    /// Clean, with hooks to pass before it merges.
    #[n(6)]
    HasHooks,
    /// Clean, apart from checks that aren't required.
    #[n(7)]
    Unstable,
    /// GitHub hasn't worked it out yet, which it does a moment after anything changes.
    #[serde(rename = "UNKNOWN")]
    #[n(8)]
    Computing,
    /// A word this version doesn't know, or none. Named apart from GitHub's `UNKNOWN`, so it reads back as itself.
    #[default]
    #[serde(rename = "UNRECOGNISED", other)]
    #[n(9)]
    Unknown,
}

/// GitHub's `reviewDecision`.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Review {
    #[serde(rename = "APPROVED")]
    #[n(1)]
    Approved,
    #[serde(rename = "CHANGES_REQUESTED")]
    #[n(2)]
    ChangesRequested,
    #[serde(rename = "REVIEW_REQUIRED")]
    #[n(3)]
    Required,
    /// The repository doesn't ask for one. GitHub leaves it empty.
    #[default]
    #[serde(rename = "")]
    #[n(4)]
    NotRequired,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

/// GitHub's `mergeQueueEntry.state`.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QueueState {
    #[n(1)]
    AwaitingChecks,
    /// The queue is held, such as while a merge it started finishes.
    #[n(2)]
    Locked,
    /// Passed, and merges when its turn comes.
    #[n(3)]
    Mergeable,
    #[n(4)]
    Queued,
    /// It can't merge, and leaves the queue.
    #[n(5)]
    Unmergeable,
    #[serde(other)]
    #[n(6)]
    Unknown,
}

impl QueueState {
    /// Whether the queue has it, to merge in its turn, which one it can't merge it has no longer.
    pub fn holds(self) -> bool {
        match self {
            QueueState::AwaitingChecks | QueueState::Locked | QueueState::Mergeable | QueueState::Queued => true,
            QueueState::Unmergeable | QueueState::Unknown => false,
        }
    }
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LeftQueue {
    #[n(1)]
    pub at_ms: i64,
    /// GitHub's word for why, such as `failed_checks` or `manual`, or empty when it gives none.
    #[n(2)]
    pub reason: String,
}

/// Against the pull request's head on GitHub, as of the last fetch.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Local {
    /// Files changed and not committed.
    #[n(1)]
    pub uncommitted: u32,
    /// Commits here that the pull request doesn't have and that haven't been pushed, since GitHub's word on its head
    /// can lag a push.
    #[n(2)]
    pub ahead: u32,
    #[n(3)]
    pub behind: u32,
}
