use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::model::GithubRepositoryName;

/// The project of the workspace whose worker asks, so an agent can't read another.
#[derive(Clone, Copy, Debug)]
pub struct ReadProject;

impl Ask for ReadProject {
    type Answer = ProjectRead;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::ReadProject
    }
}

/// A project as an agent reads it, without its repositories' addresses, which are often folders on the hub's machine.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProjectRead {
    pub name: String,
    /// In the project's order.
    pub repositories: Vec<RepositoryRead>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RepositoryRead {
    /// Unique in the project, as `start_workspace`'s `repository` takes it.
    pub name: String,
    /// `owner/name`, for one on GitHub, once GitHub has said which repository it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GithubRepositoryName>,
    /// Whether the asking workspace is made from it.
    #[serde(default)]
    pub asking: bool,
}

impl Answer for ProjectRead {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::ProjectRead(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}
