use protocol::client::ApiError;
use protocol::model::{
    Checks as JudgedChecks, CommitId, GithubRepositoryName, History, LeftQueue, PrState, PullRequest,
    PullRequestNumber, Read, Stack, StackMember, Summary,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::parse::{Metadata, Policy, ReportedCheck, time};
use super::said::{array, changed, incomplete, string};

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

pub(super) fn stack(pr: &Value, metadata: &Metadata, members: Option<Vec<StackMember>>) -> Result<Stack, ApiError> {
    Ok(Stack {
        destination: metadata.destination.as_str().into(),
        dependencies: metadata.dependencies.clone(),
        linear: linear(pr, metadata)?,
        members,
    })
}

/// Whether the one under it is an ancestor of its head, from a comparison that has to be of the commits it was read at.
fn linear(pr: &Value, metadata: &Metadata) -> Result<Option<bool>, ApiError> {
    if metadata.dependencies.is_empty() {
        return Ok(Some(true));
    }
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

/// No checks for one that's merged or closed, since they no longer matter. Without rules, an open one's requirements
/// aren't known.
pub fn judged(checks: Checks, summary: &Summary, rules: Option<&Rules>) -> JudgedChecks {
    let done = matches!(summary.state, PrState::Merged | PrState::Closed);
    let empty = Rules::default();
    let observed = if done { Vec::new() } else { rules.unwrap_or(&empty).checks(checks.reported) };
    JudgedChecks { revision: checks.revision, requirements_known: done || rules.is_some(), checks: observed }
}

pub fn observe(
    repository: GithubRepositoryName,
    number: PullRequestNumber,
    facets: PullFacets,
    rules: Option<&Rules>,
    read_at_ms: i64,
) -> PullRequest {
    let PullFacets { summary, history, stack, checks } = facets;
    let checks = judged(checks, &summary, rules);
    let read = |said| Read { said, read_at_ms };
    PullRequest {
        repository,
        number,
        summary: read(summary),
        history: Some(Read { said: history, read_at_ms }),
        stack: Some(Read { said: stack, read_at_ms }),
        checks: Some(Read { said: checks, read_at_ms }),
    }
}

/// Each read at the same moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullFacets {
    pub summary: Summary,
    pub history: History,
    pub stack: Stack,
    pub checks: Checks,
}
