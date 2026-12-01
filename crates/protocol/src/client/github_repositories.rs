use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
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

impl Request for GithubRepositoryList {
    type Reply = GithubRepositories;

    fn into_request(self) -> ClientRequest {
        ClientRequest::GithubRepositoryList(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubRepositories {
    pub repositories: Vec<GithubRepositorySeen>,
    /// `None` on the last page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
}

impl Reply for GithubRepositories {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::GithubRepositories(repositories) = response else { return Err(response) };
        Ok(repositories)
    }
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
