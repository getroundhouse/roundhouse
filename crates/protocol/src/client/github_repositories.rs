use serde::{Deserialize, Serialize};

use crate::model::{GithubAccountId, GithubRepositoryId, GithubRepositoryName};

/// Every connected account's in one list, by owner and name, each repository once, with the accounts that can see it.
/// `search` is matched in the owner and name, whatever its case.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct GithubRepositoryList {
    /// Empty for every repository.
    #[serde(default)]
    pub search: String,
    /// The `after` the page before gave, to list the page after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositories {
    pub repositories: Vec<GithubRepositorySeen>,
    /// `None` on the last page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositorySeen {
    pub id: GithubRepositoryId,
    /// As GitHub writes them now.
    pub repository: GithubRepositoryName,
    pub private: bool,
    /// The default's first.
    pub seen_by: Vec<GithubAccountId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ListRepositoryOwners {
    /// A local dialog can check support before anyone opens the owner menu, without contacting GitHub.
    pub include_github: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepositoryOwners {
    pub owners: Vec<RepositoryOwner>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepositoryOwner {
    pub account: GithubAccountId,
    pub login: crate::model::GithubUsername,
    pub internal: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryVisibility {
    Private,
    Public,
    Internal,
}
