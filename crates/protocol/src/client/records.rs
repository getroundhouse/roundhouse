use serde::{Deserialize, Serialize};

use super::{ClientRequest, ClientResponse, Reply, Request};
use crate::model::{ClientRequestId, CloneSettings, GithubRepositoryId, Project, ProjectId, RepoUrl};

/// `path` is in a checkout on the hub's machine. A worker there reads the address its `origin` fetches from, which the
/// feed then tells of. Adding the same repository again returns the first record, and has its address read again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RepoAdd {
    pub path: String,
}

impl Request for RepoAdd {
    type Reply = Project;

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
    type Reply = Project;

    fn into_request(self) -> ClientRequest {
        ClientRequest::RepoAddLinked(self)
    }
}

impl Reply for Project {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Repo(project) = response else { return Err(response) };
        Ok(project)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProjectList;

impl Request for ProjectList {
    type Reply = Projects;

    fn into_request(self) -> ClientRequest {
        ClientRequest::RepoList
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Projects {
    #[serde(rename = "repos")]
    pub projects: Vec<Project>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repositories: Vec<crate::model::Repository>,
}

impl Reply for Projects {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::Repos(projects) = response else { return Err(response) };
        Ok(projects)
    }
}

/// A single add, in the order shown in the dialog. A retry carries the same ID, including after a lost reply.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectAdd {
    pub client_request_id: ClientRequestId,
    pub project: AddTo,
    pub repositories: Vec<RepositoryChoice>,
    /// Absent when the app can't choose folders on this hub. Those clones are managed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clones: Option<CloneSettings>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AddTo {
    New { name: String },
    Existing { id: ProjectId },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepositoryChoice {
    Folder { path: String },
    Github { id: GithubRepositoryId },
}

impl Request for ProjectAdd {
    type Reply = ProjectAddition;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProjectAdd(self)
    }
}

/// The folder picker asks for the address before the person confirms the plan. The hub checks it again on add.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CheckProjectFolder {
    pub path: String,
}

impl Request for CheckProjectFolder {
    type Reply = ProjectFolder;

    fn into_request(self) -> ClientRequest {
        ClientRequest::CheckProjectFolder(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectFolder {
    pub path: String,
    pub has_address: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<crate::model::GithubRepositoryName>,
}

impl Reply for ProjectFolder {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ProjectFolder(folder) = response else { return Err(response) };
        Ok(folder)
    }
}

/// The app can follow or cancel an active add by ID even after reconnecting. An inactive ID has no steps.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectProgress {
    pub client_request_id: ClientRequestId,
    pub cancel: bool,
}

impl Request for ProjectProgress {
    type Reply = ProjectAddition;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProjectProgress(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct ProjectAddition {
    pub steps: Vec<RepositoryStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<ProjectId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RepositoryStep {
    Waiting,
    Checking,
    Cloning,
    Ready,
    Failed {
        message: String,
    },
    #[serde(other)]
    Unknown,
}

impl Reply for ProjectAddition {
    fn read(response: ClientResponse) -> Result<Self, ClientResponse> {
        let ClientResponse::ProjectAddition(adding) = response else { return Err(response) };
        Ok(adding)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectRename {
    pub id: ProjectId,
    pub name: String,
}

impl Request for ProjectRename {
    type Reply = Project;

    fn into_request(self) -> ClientRequest {
        ClientRequest::ProjectRename(self)
    }
}
