//! Facets that cost more to read than the summary are each read on its own, as `docs/principles/outside-systems.md`
//! says.

use serde::{Deserialize, Serialize};

use super::super::references::About;
use super::super::{BranchName, CommitId, GithubRepositoryName, PullRequestNumber};
use super::status::{LeftQueue, MergeState, PrState, QueueState, Review};

/// A facet that's `None` hasn't been read, and nothing is to be taken from it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub repository: GithubRepositoryName,
    pub number: PullRequestNumber,
    pub summary: Read<Summary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Read<History>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack: Option<Read<Stack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks: Option<Read<Checks>>,
}

/// `read_at_ms` is when the read began.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Read<T> {
    pub said: T,
    pub read_at_ms: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub about: About,
    pub state: PrState,
    pub is_draft: bool,
    #[serde(default)]
    pub review: Review,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<QueueState>,
    #[serde(default)]
    pub merge_state: MergeState,
    pub mergeable: Mergeability,
    pub base_branch: BranchName,
    pub head: CommitId,
    /// Where its base branch is.
    pub base: CommitId,
    pub added: u32,
    pub removed: u32,
    /// As GitHub rolls up its newest commit's checks, required or not. `None` when it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rollup: Option<ChecksRollup>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct History {
    /// When a review last requested changes, unless that review was dismissed. The summary's `review` can't say when,
    /// since GitHub keeps it at `ChangesRequested` through every later review that asks again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes_requested_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_queue: Option<LeftQueue>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    /// Its stack's trunk, or the branch it merges into when it's in none.
    pub destination: BranchName,
    /// Those open under it, lowest first.
    pub dependencies: Vec<PullRequestNumber>,
    /// Whether the one just under it is an ancestor of its head. `None` when that couldn't be told, which never means
    /// it is.
    pub linear: Option<bool>,
}

/// The checks on the commit GitHub gives them on, which is the head, or the merge queue's test merge of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Checks {
    /// `None` when GitHub has none, so no checks are known.
    pub revision: Option<CommitId>,
    /// Whether the rules of its base branch could be read, without which an empty list isn't success.
    pub requirements_known: bool,
    pub checks: Vec<ObservedCheck>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ObservedCheck {
    pub name: String,
    /// Tells providers and workflows with the same check name apart.
    pub source: String,
    pub url: Option<String>,
    pub state: CheckState,
    pub required: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Passed,
    Failed,
    Pending,
    #[serde(other)]
    Unknown,
}

/// GitHub's `mergeable`.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Mergeability {
    Mergeable,
    Conflicting,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChecksRollup {
    Passed,
    Failed,
    /// Queued, running, or waiting to be reported.
    Running,
    #[serde(other)]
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
