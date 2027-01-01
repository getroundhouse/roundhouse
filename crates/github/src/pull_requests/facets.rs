use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{
    Checks as JudgedChecks, CommitId, GithubRepositoryName, History, LeftQueue, PrState, PullRequest,
    PullRequestNumber, Read, Stack, Summary,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::parse::{Metadata, Policy, ReportedCheck, time};
use super::said::{array, changed, incomplete, string};
use super::stacks::StackMembership;

/// The checks on a pull request's head, or the merge queue's test merge of it, before its base branch's rules say which
/// are required.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    /// The head as they were read, so a newer head's checks aren't taken for them.
    pub head: CommitId,
    /// `None` when GitHub has none.
    pub revision: Option<CommitId>,
    pub reported: Vec<ReportedCheck>,
}

/// A branch's rules for the checks a pull request into it needs.
pub type Rules = Policy;

pub(super) fn history(pr: &Value) -> Result<History, ApiError> {
    let last = array(&pr["reviews"], "nodes")?.last();
    let left_queue = match array(&pr["timelineItems"], "nodes")?.last() {
        Some(event) if event["reason"] != "merged" => {
            let reason = if event["reason"].is_null() { String::new() } else { string(event, "reason")? };
            Some(LeftQueue { at_ms: time(&event["createdAt"])?, reason })
        }
        Some(_) | None => None,
    };
    Ok(History { changes_requested_at_ms: last.map(|review| time(&review["submittedAt"])).transpose()?, left_queue })
}

pub(super) fn stack(pr: &Value, metadata: &Metadata, dependencies: Vec<PullRequestNumber>) -> Result<Stack, ApiError> {
    Ok(Stack {
        destination: metadata.destination.as_str().into(),
        linear: if dependencies.is_empty() { Some(true) } else { linear(pr, metadata)? },
        dependencies,
        members: None,
    })
}

/// Whether the one under it is an ancestor of its head, from a comparison that has to be of the commits it was read at.
fn linear(pr: &Value, metadata: &Metadata) -> Result<Option<bool>, ApiError> {
    let compare = &pr["baseRef"]["compare"];
    if compare.is_null() {
        return Ok(None);
    }
    if string(&compare["baseTarget"], "oid")? != metadata.base.as_str()
        || string(&compare["headTarget"], "oid")? != metadata.head.as_str()
    {
        return Err(changed());
    }
    Ok(Some(compare["behindBy"].as_u64().ok_or_else(incomplete)? == 0))
}

/// The reader has one snapshot. The cache can supply these same facts from reads at different times.
pub struct PullRead {
    pub repository: GithubRepositoryName,
    pub number: PullRequestNumber,
    pub summary: Read<Summary>,
    pub history: Option<Read<History>>,
    pub stack: Option<Read<Stack>>,
    pub checks: Option<Read<Checks>>,
}

impl PullRead {
    pub fn new(repository: GithubRepositoryName, number: PullRequestNumber, summary: Read<Summary>) -> Self {
        Self { repository, number, summary, history: None, stack: None, checks: None }
    }

    pub fn observe(self, rules: Option<&Rules>) -> PullRequest {
        let summary = self.summary;
        let checks = self.checks.filter(|read| read.said.head == summary.said.head).map(|read| {
            let done = matches!(summary.said.state, PrState::Merged | PrState::Closed);
            let empty = Rules::default();
            let checks = if done { Vec::new() } else { rules.unwrap_or(&empty).checks(read.said.reported) };
            let said =
                JudgedChecks { revision: read.said.revision, requirements_known: done || rules.is_some(), checks };
            Read { said, read_at_ms: read.read_at_ms }
        });
        PullRequest {
            repository: self.repository,
            number: self.number,
            summary,
            history: self.history,
            stack: self.stack,
            checks,
        }
    }
}

/// Each read at the same moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullFacets {
    pub summary: Summary,
    pub history: History,
    /// Per-pull facts only. A stack's ordered members are shared across all of its pull requests.
    pub stack: Stack,
    pub membership: Option<Arc<StackMembership>>,
    pub checks: Checks,
}

impl PullFacets {
    pub(super) fn observe(
        &self,
        repository: GithubRepositoryName,
        number: PullRequestNumber,
        rules: Option<&Rules>,
        read_at_ms: i64,
    ) -> PullRequest {
        PullRead {
            repository,
            number,
            summary: Read { said: self.summary.clone(), read_at_ms },
            history: Some(Read { said: self.history.clone(), read_at_ms }),
            stack: Some(Read { said: self.stack.clone(), read_at_ms }),
            checks: Some(Read { said: self.checks.clone(), read_at_ms }),
        }
        .observe(rules)
    }
}
