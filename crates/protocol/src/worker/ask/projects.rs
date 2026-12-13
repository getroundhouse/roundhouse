use serde::{Deserialize, Serialize};

use crate::model::GithubRepositoryName;

/// The project of the workspace whose worker asks, so an agent can't read another.
#[derive(Clone, Copy, Debug)]
pub struct ReadProject;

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
