use serde::{Deserialize, Serialize};

use crate::model::GithubRepositoryName;

/// A project as an agent reads it, without its repositories' addresses, which are often folders on the hub's machine.
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectRead {
    pub images: Vec<ImageSetup>,
    pub name: String,
    /// In the project's order.
    pub repositories: Vec<RepositoryRead>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RepositoryRead {
    /// Unique in the project, as `start_workspace`'s `repository` takes it.
    pub name: String,
    /// `owner/name`, for one on GitHub, once GitHub has said which repository it is.
    pub github: Option<GithubRepositoryName>,
    /// Whether the asking workspace is made from it.
    pub asking: bool,
}

/// Only the image configuration and the latest build on providers with base images.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ImageSetup {
    pub provider: crate::model::ProviderName,
    /// Of the script, which an agent gives with a change to it.
    pub revision: String,
    pub script: String,
    pub size: Option<crate::provider::Size>,
    pub latest: Option<crate::model::ImageBuild>,
}
