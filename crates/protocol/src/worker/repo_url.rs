use serde::{Deserialize, Serialize};

use super::{Reply, Request, WorkerRequest, WorkerResponse};
use crate::model::RepoUrl;

/// `origin`'s first URL, as `git remote get-url origin` gives it under the machine's own config, so the person's
/// `insteadOf` applies but not the git credential's rewriting. Any credential in it is cut out, so the hub is never
/// sent one. Answered with none when there's no `origin`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ReadRepoUrl {
    pub path: String,
}

impl Request for ReadRepoUrl {
    type Reply = RepoUrlReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::ReadRepoUrl(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepoUrlReply {
    pub url: Option<RepoUrl>,
}

impl Reply for RepoUrlReply {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::RepoUrl(read) = response else { return Err(response) };
        Ok(read)
    }
}

/// Makes a normal checkout in a folder the person chose. A retry may find the same checkout already there.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CloneRepository {
    pub url: RepoUrl,
    pub path: String,
}

impl Request for CloneRepository {
    type Reply = RepoUrlReply;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::CloneRepository(self)
    }
}
