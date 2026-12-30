//! None holds a time, since [`Observed`](super::Observed) says when each was read, so a read that finds the
//! same says the same.

use serde::{Deserialize, Serialize};

use crate::model::{
    About, Checks, CommitId, GithubRepositoryName, History, IssueNumber, IssueSummary, Local, OwnPullRequest,
    PullRequest, PullRequestNumber, Reference, ReferenceAsk, RepoUrl, Stack, Summary,
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReferenceSaid {
    Issue(IssueSaid),
    PullRequest(PullRequestSaid),
    /// None the hub can see, as in a private repository its token can't read.
    Missing,
    /// A chip draws it as it draws one that isn't known.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct IssueSaid {
    /// As GitHub names it, which can differ in case from how it was asked for.
    pub repository: GithubRepositoryName,
    pub number: IssueNumber,
    pub summary: IssueSummary,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestSaid {
    #[n(1)]
    pub repository: GithubRepositoryName,
    #[n(2)]
    pub number: PullRequestNumber,
    #[n(3)]
    pub summary: Summary,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnPullRequestSaid {
    /// `None` where the workspace's branch has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub pull_request: Option<OwnSummary>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnSummary {
    #[n(1)]
    pub pull_request: PullRequestSaid,
    #[n(2)]
    pub local: Local,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct OwnPullRequestDetail {
    /// `None` where the workspace's branch has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub pull_request: Option<PullRequestDetail>,
}

/// A client puts these with the summary in the workspace detail only where that summary is of the same pull request
/// at `head`, so a push is never shown with the checks of the commit before it.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestDetail {
    #[n(1)]
    pub repository: GithubRepositoryName,
    #[n(2)]
    pub number: PullRequestNumber,
    /// The commit the summary was at when these were read.
    #[n(3)]
    pub head: CommitId,
    /// By the rules of the branch it merges into. `None` where they haven't been read for `head`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub checks: Option<Checks>,
    /// `None` where it hasn't been read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub history: Option<History>,
    /// `None` where it hasn't been read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub stack: Option<Stack>,
}

impl ReferenceSaid {
    pub fn of(found: Option<&Reference>) -> Option<Self> {
        Some(match found {
            None => ReferenceSaid::Missing,
            Some(Reference::Issue(issue)) => ReferenceSaid::Issue(IssueSaid {
                repository: issue.repository.clone(),
                number: issue.number,
                summary: issue.summary.said.clone(),
            }),
            Some(Reference::PullRequest(pull_request)) => ReferenceSaid::PullRequest(PullRequestSaid::of(pull_request)),
            Some(Reference::Unknown) => return None,
        })
    }

    pub fn asked(&self) -> Option<ReferenceAsk> {
        match self {
            ReferenceSaid::Issue(issue) => {
                Some(ReferenceAsk { repository: issue.repository.clone(), number: issue.number })
            }
            ReferenceSaid::PullRequest(pull_request) => Some(ReferenceAsk {
                repository: pull_request.repository.clone(),
                number: IssueNumber::try_from(pull_request.number.get()).ok()?,
            }),
            ReferenceSaid::Missing | ReferenceSaid::Unknown => None,
        }
    }

    pub fn about(&self) -> Option<&About> {
        match self {
            ReferenceSaid::Issue(issue) => Some(&issue.summary.about),
            ReferenceSaid::PullRequest(pull_request) => Some(&pull_request.summary.about),
            ReferenceSaid::Missing | ReferenceSaid::Unknown => None,
        }
    }
}

impl PullRequestSaid {
    pub fn of(pull_request: &PullRequest) -> Self {
        Self {
            repository: pull_request.repository.clone(),
            number: pull_request.number,
            summary: pull_request.summary.said.clone(),
        }
    }
}

impl OwnSummary {
    pub fn of(own: &OwnPullRequest) -> Self {
        Self { pull_request: PullRequestSaid::of(&own.pull_request), local: own.local }
    }
}

impl PullRequestDetail {
    pub fn of(pull_request: &PullRequest) -> Self {
        Self {
            repository: pull_request.repository.clone(),
            number: pull_request.number,
            head: pull_request.summary.said.head.clone(),
            checks: pull_request.checks_said().cloned(),
            history: pull_request.history_said().cloned(),
            stack: pull_request.stack_said().cloned(),
        }
    }
}

/// Asked for by its ID, which a rename or a move to another owner doesn't change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositorySaid {
    pub repository: GithubRepositoryName,
    /// GitHub's `url`.
    pub https: RepoUrl,
    /// GitHub's `sshUrl`.
    pub ssh: RepoUrl,
}
