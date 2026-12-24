use serde::{Deserialize, Serialize};

use super::super::{GithubRepositoryName, IssueNumber};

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
}
