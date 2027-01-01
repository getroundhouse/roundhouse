//! Facets that cost more to read than the summary are each read on its own, as `docs/principles/outside-systems.md`
//! says.

use serde::{Deserialize, Serialize};

use super::super::references::About;
use super::super::{BranchName, CommitId, GithubRepositoryName, PullRequestNumber};
use super::status::{LeftQueue, MergeState, PrState, QueueState, Review};

/// A facet that's `None` hasn't been read, and nothing is to be taken from it.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    #[n(1)]
    pub repository: GithubRepositoryName,
    #[n(2)]
    pub number: PullRequestNumber,
    #[n(3)]
    pub summary: Read<Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub history: Option<Read<History>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub stack: Option<Read<Stack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub checks: Option<Read<Checks>>,
}

/// `read_at_ms` is when the read began.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Read<T> {
    #[n(1)]
    pub said: T,
    #[n(2)]
    pub read_at_ms: i64,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    #[n(1)]
    pub about: About,
    #[n(2)]
    pub state: PrState,
    #[n(3)]
    pub is_draft: bool,
    #[serde(default)]
    #[n(4)]
    pub review: Review,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub queue: Option<QueueState>,
    #[serde(default)]
    #[n(6)]
    pub merge_state: MergeState,
    #[n(7)]
    pub mergeable: Mergeability,
    #[n(8)]
    pub base_branch: BranchName,
    #[n(9)]
    pub head: CommitId,
    /// Where its base branch is.
    #[n(10)]
    pub base: CommitId,
    #[n(11)]
    pub added: u32,
    #[n(12)]
    pub removed: u32,
    /// As GitHub rolls up its newest commit's checks, required or not. `None` when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(13)]
    pub rollup: Option<ChecksRollup>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct History {
    /// When a review last requested changes, unless that review was dismissed. The summary's `review` can't say when,
    /// since GitHub keeps it at `ChangesRequested` through every later review that asks again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub changes_requested_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub left_queue: Option<LeftQueue>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    /// Its stack's trunk, or the branch it merges into when it's in none.
    #[n(1)]
    pub destination: BranchName,
    /// Those open under it, lowest first.
    #[n(2)]
    pub dependencies: Vec<PullRequestNumber>,
    /// Whether the one just under it is an ancestor of its head. `None` when that couldn't be told, which never means
    /// it is.
    #[n(3)]
    pub linear: Option<bool>,
    /// All pull requests in GitHub's stack, lowest first. Omitted when unstacked, unread or following a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub members: Option<Vec<StackMember>>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StackMember {
    #[n(1)]
    pub number: PullRequestNumber,
    #[n(2)]
    pub title: String,
    #[n(3)]
    pub url: String,
    #[n(4)]
    pub head: CommitId,
    #[n(5)]
    pub base: CommitId,
    /// GitHub's combined status for the pull request, when it has checks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub rollup: Option<ChecksRollup>,
    /// Older hubs included only open members and omitted their state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub state: Option<PrState>,
}

/// The checks on the commit GitHub gives them on, which is the head, or the merge queue's test merge of it.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    /// `None` when GitHub has none, so no checks are known.
    #[n(1)]
    pub revision: Option<CommitId>,
    /// Whether the rules of its base branch could be read, without which an empty list isn't success.
    #[n(2)]
    pub requirements_known: bool,
    #[n(3)]
    pub checks: Vec<ObservedCheck>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ObservedCheck {
    #[n(1)]
    pub name: String,
    /// Tells providers and workflows with the same check name apart.
    #[n(2)]
    pub source: String,
    #[n(3)]
    pub url: Option<String>,
    #[n(4)]
    pub state: CheckState,
    #[n(5)]
    pub required: bool,
    /// Older peers send only `state`. Use [`Self::failure_reason`] to include failures with no known reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub failure: Option<CheckFailure>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckFailure {
    #[n(1)]
    Failure,
    #[n(2)]
    TimedOut,
    #[n(4)]
    Cancelled,
    #[n(5)]
    ActionRequired,
    #[n(6)]
    Stale,
    #[n(7)]
    StartupFailure,
    /// A commit status, which has no job conclusion.
    #[n(8)]
    StatusFailure,
    #[n(9)]
    StatusError,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

impl ObservedCheck {
    pub fn failure_reason(&self) -> Option<CheckFailure> {
        (self.state == CheckState::Failed).then(|| self.failure.unwrap_or(CheckFailure::Unknown))
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    #[n(1)]
    Passed,
    #[n(2)]
    Failed,
    #[n(3)]
    Pending,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

/// GitHub's `mergeable`.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mergeability {
    #[n(1)]
    Mergeable,
    #[n(2)]
    Conflicting,
    #[serde(other)]
    #[n(3)]
    Unknown,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChecksRollup {
    #[n(1)]
    Passed,
    #[n(2)]
    Failed,
    /// Queued, running, or waiting to be reported.
    #[n(3)]
    Running,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CheckCounts {
    pub passed: u32,
    pub failed: u32,
    /// Queued or running, or a state this version doesn't know.
    pub pending: u32,
}

impl Checks {
    pub fn required_pending(&self) -> bool {
        self.checks.iter().any(|check| check.required && check.state == CheckState::Pending)
    }

    /// Jobs that ran and failed or timed out. A cancellation can block a merge too.
    pub fn failed_jobs(&self) -> impl Iterator<Item = &ObservedCheck> {
        self.checks
            .iter()
            .filter(|check| matches!(check.failure_reason(), Some(CheckFailure::Failure | CheckFailure::TimedOut)))
    }

    pub fn counts(&self) -> CheckCounts {
        let mut counts = CheckCounts::default();
        for check in &self.checks {
            match check.state {
                CheckState::Passed => counts.passed += 1,
                CheckState::Failed => counts.failed += 1,
                CheckState::Pending | CheckState::Unknown => counts.pending += 1,
            }
        }
        counts
    }
}

impl PullRequest {
    pub fn said(&self) -> &Summary {
        &self.summary.said
    }

    pub fn queued(&self) -> bool {
        self.said().queue.is_some_and(QueueState::holds)
    }

    /// Whether the one under it is an ancestor of its head, where its stack was read.
    pub fn linear(&self) -> Option<bool> {
        self.stack_said().and_then(|stack| stack.linear)
    }

    pub fn history_said(&self) -> Option<&History> {
        self.history.as_ref().map(|read| &read.said)
    }

    pub fn stack_said(&self) -> Option<&Stack> {
        self.stack.as_ref().map(|read| &read.said)
    }

    pub fn checks_said(&self) -> Option<&Checks> {
        self.checks.as_ref().map(|read| &read.said)
    }

    /// Compares what each facet said, not when it was read.
    pub fn says_the_same(&self, other: &PullRequest) -> bool {
        (self.repository == other.repository && self.number == other.number && self.said() == other.said())
            && self.history_said() == other.history_said()
            && self.stack_said() == other.stack_said()
            && self.checks_said() == other.checks_said()
    }
}
