use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{GithubRepositoryId, Repo, RepoUrl};

/// `path` is in a checkout on the hub's machine. A worker there reads the address its `origin` fetches from, which the
/// feed then tells of. Adding the same repository again returns the first record, and has its address read again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RepoAdd {
    pub path: String,
}

impl Request for RepoAdd {
    type Reply = Repo;

    fn into_request(self) -> ClientRequest {
        ClientRequest::RepoAdd(self)
    }
}

/// Adds a repository with no checkout on the hub's machine, linked at once, as [`Linking`](crate::model::Linking) says.
/// A workspace on any machine clones it. Adding the same repository again returns the first record. Refused with
/// `NotFound` for a repository on github.com that no connected account can see, and with `Unavailable` while GitHub
/// can't say.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RepoAddLinked {
    pub repository: RepoToAdd,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum RepoToAdd {
    Github { id: GithubRepositoryId },
    Address { url: RepoUrl },
}

impl Request for RepoAddLinked {
    type Reply = Repo;

    fn into_request(self) -> ClientRequest {
        ClientRequest::RepoAddLinked(self)
    }
}

impl Reply for Repo {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Repo(repo) = response else { return Err(response) };
        Ok(repo)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RepoList;

impl Request for RepoList {
    type Reply = Repos;

    fn into_request(self) -> ClientRequest {
        ClientRequest::RepoList
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Repos {
    pub repos: Vec<Repo>,
}

impl Reply for Repos {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Repos(repos) = response else { return Err(response) };
        Ok(repos)
    }
}
