use serde::{Deserialize, Serialize};

use super::super::{CommitId, GithubRepositoryName, IssueNumber};

/// Which pull request the hub found the last time it looked for a branch's.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct PullRequestLinked {
    #[n(1)]
    pub link: Option<PullRequestLink>,
}

/// Kept, since GitHub can't always say again which it was, as once its branch is deleted or its name used again.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestLink {
    /// The one it merges into, which for a clone of a fork is the one the fork was made from.
    #[n(1)]
    pub repository: GithubRepositoryName,
    #[n(2)]
    pub number: IssueNumber,
    #[n(3)]
    pub url: String,
    /// Where the workspace comparison starts for this revision of the PR. Kept with the link so a fetch or
    /// losing the GitHub cache can't move the start past the work under review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub review: Option<ReviewCommits>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ReviewCommits {
    /// The destination before integration, at the bottom of the stack for a cumulative workspace.
    #[n(1)]
    pub base: CommitId,
    #[n(2)]
    pub head: CommitId,
}
