//! Each repository asked of goes under a different alias, and each part in it under one that says which, so one query
//! carries many asks and each part of the answer finds its way back.

use protocol::model::{GithubRepositoryName, PullRequestNumber};
use serde_json::Value;

pub(super) const FIELDS: &str = "headRefName potentialMergeCommit { oid } \
    reviews(states:[CHANGES_REQUESTED],last:1) { nodes { submittedAt } } \
    timelineItems(itemTypes:[REMOVED_FROM_MERGE_QUEUE_EVENT],last:1) { nodes { \
    ... on RemovedFromMergeQueueEvent { createdAt reason } } }";

const MEMBER: &str = "title url headRefOid baseRefOid statusCheckRollup { state }";

/// `Confirm` reads a pull request again to confirm none moved while it was read, and for one with lower pull requests,
/// how far its head is behind its base's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Look(PullRequestNumber),
    Stack(PullRequestNumber, String),
    Checks { number: PullRequestNumber, after: String },
    Branch { index: usize, branch: String, after: Option<String> },
    Confirm { number: PullRequestNumber, head: Option<String> },
}

impl Part {
    pub(super) fn about(&self) -> Option<PullRequestNumber> {
        match self {
            Part::Look(number)
            | Part::Stack(number, _)
            | Part::Checks { number, .. }
            | Part::Confirm { number, .. } => Some(*number),
            Part::Branch { .. } => None,
        }
    }

    pub(super) fn alias(&self) -> String {
        match self {
            Part::Look(number) => format!("p{}", number.get()),
            Part::Stack(number, _) => format!("s{}", number.get()),
            Part::Checks { number, .. } => format!("c{}", number.get()),
            Part::Branch { index, .. } => format!("b{index}"),
            Part::Confirm { number, .. } => format!("v{}", number.get()),
        }
    }

    fn written(&self) -> String {
        let alias = self.alias();
        match self {
            Part::Look(number) => {
                let (rollup, summary) = (rollup(*number, None), crate::references::pull_request_summary());
                format!(
                    "{alias}: pullRequest(number:{}) {{ {FIELDS} {summary} {} {rollup} }}",
                    number.get(),
                    stack(None, MEMBER)
                )
            }
            Part::Stack(number, after) => {
                format!("{alias}: pullRequest(number:{}) {{ headRefOid {} }}", number.get(), stack(Some(after), MEMBER))
            }
            Part::Checks { number, after, .. } => {
                format!(
                    "{alias}: pullRequest(number:{}) {{ headRefOid potentialMergeCommit {{ oid }} {} }}",
                    number.get(),
                    rollup(*number, Some(after))
                )
            }
            Part::Branch { branch, after, .. } => requirements(&alias, branch, after.as_deref()),
            Part::Confirm { number, head } => {
                let compare = head.as_ref().map_or_else(String::new, |head| {
                    format!(
                        "baseRef {{ compare(headRef:{}) {{ behindBy baseTarget {{ oid }} headTarget {{ oid }} }} }}",
                        quote(head)
                    )
                });
                let summary = crate::references::pull_request_summary();
                format!(
                    "{alias}: pullRequest(number:{}) {{ {FIELDS} {summary} {} {compare} }}",
                    number.get(),
                    stack(None, "")
                )
            }
        }
    }
}

/// Under the alias `r` and `index`.
pub(super) struct Asked<'a> {
    pub(super) index: usize,
    pub(super) repository: &'a GithubRepositoryName,
    pub(super) parts: Vec<Part>,
}

pub(super) fn query(asked: &[Asked<'_>]) -> String {
    let repositories: Vec<String> = asked
        .iter()
        .map(|asked| {
            let parts: Vec<String> = asked.parts.iter().map(Part::written).collect();
            format!(
                "r{}: repository({}) {{ nameWithOwner url {} }}",
                asked.index,
                named(asked.repository),
                parts.join(" ")
            )
        })
        .collect();
    format!("query {{ {} rateLimit {{ limit remaining resetAt }} }}", repositories.join(" "))
}

pub(crate) fn named(repository: &GithubRepositoryName) -> String {
    let name = repository.as_str().split_once('/').map_or("", |(_, name)| name);
    format!("owner:{},name:{}", quote(repository.owner()), quote(name))
}

pub(super) fn quote(value: &str) -> String {
    Value::String(value.to_owned()).to_string()
}

fn cursor(after: Option<&str>) -> String {
    after.map_or_else(String::new, |after| format!(",after:{}", quote(after)))
}

fn stack(after: Option<&str>, details: &str) -> String {
    format!(
        "stackEntry {{ position }} stack {{ baseRefName entries(first:100{}) {{ totalCount nodes {{ position \
        pullRequest {{ number state {details} }} }} pageInfo {{ hasNextPage endCursor }} }} }}",
        cursor(after)
    )
}

fn rollup(number: PullRequestNumber, after: Option<&str>) -> String {
    format!(
        "statusCheckRollup {{ commit {{ oid }} contexts(first:100{after}) {{ nodes {{ __typename \
        ... on CheckRun {{ id name url status conclusion startedAt isRequired(pullRequestNumber:{n}) checkSuite {{ \
        createdAt commit {{ oid }} app {{ databaseId }} workflowRun {{ runNumber workflow {{ id }} }} }} }} \
        ... on StatusContext {{ id context targetUrl state createdAt isRequired(pullRequestNumber:{n}) commit {{ oid }} }} \
        }} pageInfo {{ hasNextPage endCursor }} }} }}",
        n = number.get(),
        after = cursor(after)
    )
}

fn requirements(alias: &str, branch: &str, after: Option<&str>) -> String {
    format!(
        "{alias}: ref(qualifiedName:{branch}) {{ refUpdateRule {{ requiredStatusCheckContexts }} branchProtectionRule {{ \
        requiresStatusChecks requiredStatusChecks {{ context app {{ databaseId }} }} }} \
        rules(first:100{after}) {{ nodes {{ type repositoryRuleset {{ enforcement }} parameters {{ \
        ... on RequiredStatusChecksParameters {{ requiredStatusChecks {{ context integrationId }} }} }} }} \
        pageInfo {{ hasNextPage endCursor }} }} }}",
        branch = quote(&format!("refs/heads/{branch}")),
        after = cursor(after)
    )
}
