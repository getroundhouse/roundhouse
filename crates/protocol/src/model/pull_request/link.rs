use serde::{Deserialize, Serialize};

use super::super::{GithubRepositoryName, IssueNumber};

/// Which pull request the hub found the last time it looked for a branch's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(transparent)]
pub struct PullRequestLinked {
    pub link: Option<PullRequestLink>,
}

/// Kept, since GitHub can't always say again which it was, as once its branch is deleted or its name used again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PullRequestLink {
    /// The one it merges into, which for a clone of a fork is the one the fork was made from.
    pub repository: GithubRepositoryName,
    pub number: IssueNumber,
    pub url: String,
}
