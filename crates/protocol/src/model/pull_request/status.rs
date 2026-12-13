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
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrState {
    Open,
    Closed,
    Merged,
    #[serde(other)]
    Unknown,
}

/// GitHub's `mergeStateStatus`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MergeState {
    /// Behind its base, which the repository needs it to be up to date with.
    Behind,
    /// Held back by the repository's rules, such as a required review or check.
    Blocked,
    Clean,
    /// Conflicts with its base.
    Dirty,
    Draft,
    /// Clean, with hooks to pass before it merges.
    HasHooks,
    /// Clean, apart from checks that aren't required.
    Unstable,
    /// GitHub hasn't worked it out yet, which it does a moment after anything changes.
    #[serde(rename = "UNKNOWN")]
    Computing,
    /// A word this version doesn't know, or none. Named apart from GitHub's `UNKNOWN`, so it reads back as itself.
    #[default]
    #[serde(rename = "UNRECOGNISED", other)]
    Unknown,
}

/// GitHub's `reviewDecision`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Review {
    #[serde(rename = "APPROVED")]
    Approved,
    #[serde(rename = "CHANGES_REQUESTED")]
    ChangesRequested,
    #[serde(rename = "REVIEW_REQUIRED")]
    Required,
    /// The repository doesn't ask for one. GitHub leaves it empty.
    #[default]
    #[serde(rename = "")]
    NotRequired,
    #[serde(other)]
    Unknown,
}

/// GitHub's `mergeQueueEntry.state`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QueueState {
    AwaitingChecks,
    /// The queue is held, such as while a merge it started finishes.
    Locked,
    /// Passed, and merges when its turn comes.
    Mergeable,
    Queued,
    /// It can't merge, and leaves the queue.
    Unmergeable,
    #[serde(other)]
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LeftQueue {
    pub at_ms: i64,
    /// GitHub's word for why, such as `failed_checks` or `manual`, or empty when it gives none.
    pub reason: String,
}

/// Against the pull request's head on GitHub, as of the last fetch.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Local {
    /// Files changed and not committed.
    pub uncommitted: u32,
    /// Commits here that the pull request doesn't have and that haven't been pushed, since GitHub's word on its head
    /// can lag a push.
    pub ahead: u32,
    pub behind: u32,
}
