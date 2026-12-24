use serde::{Deserialize, Serialize};

use crate::model::{GithubAccountId, GithubRepositoryId, GithubRepositoryName};

/// Every connected account's in one list, by owner and name, each repository once, with the accounts that can see it.
/// `search` is matched in the owner and name, whatever its case.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct GithubRepositoryList {
    /// Empty for every repository.
    #[n(1)]
    pub search: String,
    /// The `after` the page before gave, to list the page after it.
    #[n(2)]
    pub after: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositories {
    #[n(1)]
    pub repositories: Vec<GithubRepositorySeen>,
    /// `None` on the last page.
    #[n(2)]
    pub after: Option<String>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositorySeen {
    #[n(1)]
    pub id: GithubRepositoryId,
    /// As GitHub writes them now.
    #[n(2)]
    pub repository: GithubRepositoryName,
    #[n(3)]
    pub private: bool,
    /// The default's first.
    #[n(4)]
    pub seen_by: Vec<GithubAccountId>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryOwners {
    #[n(1)]
    pub owners: Vec<RepositoryOwner>,
}

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepositoryOwner {
    #[n(1)]
    pub account: GithubAccountId,
    #[n(2)]
    pub login: crate::model::GithubUsername,
    #[n(3)]
    pub internal: bool,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RepositoryVisibility {
    #[n(1)]
    Private,
    #[n(2)]
    Public,
    #[n(3)]
    Internal,
}
