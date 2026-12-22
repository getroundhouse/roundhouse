use serde::{Deserialize, Serialize};

use crate::model::{ClientRequestId, CloneSettings, GithubRepositoryId, ProjectId};

/// A single add, in the order shown in the dialog. Sending it again after a timeout or disconnect keeps the same ID.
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
    New {
        name: String,
    },
    Existing {
        id: ProjectId,
    },
    /// A single save. Older hubs reject this variant rather than applying only the additions.
    Edit {
        id: ProjectId,
        expected: crate::model::Rev,
        remove: Vec<crate::model::RepositoryId>,
        force: bool,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepositoryChoice {
    Folder {
        path: String,
    },
    Github {
        id: GithubRepositoryId,
    },
    NewLocal {
        name: String,
    },
    NewGithub {
        create: NewGithub,
    },
    /// An explicit request to initialize a plain folder or link a checkout. An existing row keeps its ID.
    SetUpFolder {
        path: String,
        initialize: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repository: Option<crate::model::RepositoryId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        github: Option<GithubTarget>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewGithub {
    pub account: crate::model::GithubAccountId,
    pub repository: crate::model::GithubRepositoryName,
    pub visibility: super::github_repositories::RepositoryVisibility,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GithubTarget {
    New { create: NewGithub },
    Existing { id: GithubRepositoryId },
}

impl RepositoryChoice {
    pub fn folder(&self) -> Option<&str> {
        match self {
            Self::Folder { path } | Self::SetUpFolder { path, .. } => Some(path),
            Self::Github { .. } | Self::NewGithub { .. } | Self::NewLocal { .. } => None,
        }
    }

    pub fn github_id(&self) -> Option<&GithubRepositoryId> {
        match self {
            Self::Github { id } | Self::SetUpFolder { github: Some(GithubTarget::Existing { id }), .. } => Some(id),
            Self::Folder { .. } | Self::NewGithub { .. } | Self::NewLocal { .. } | Self::SetUpFolder { .. } => None,
        }
    }
}

/// The folder picker asks for the address before the person confirms the plan. The hub checks it again on add.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CheckProjectFolder {
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectFolder {
    pub path: String,
    pub has_address: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<FolderState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<crate::model::GithubRepositoryName>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FolderState {
    OutsideGit,
    NoCommits,
    HasCommits,
    #[serde(other)]
    Unknown,
}

/// The app can follow or cancel an active add by ID even after reconnecting. An inactive ID has no steps.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectProgress {
    pub client_request_id: ClientRequestId,
    pub cancel: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct ProjectAddition {
    pub steps: Vec<RepositoryStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<ProjectId>,
    /// If another row fails, reuse what this attempt has already made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prepared: Vec<(usize, RepositoryChoice)>,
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangeProject {
    pub id: ProjectId,
    pub expected: crate::model::Rev,
    pub change: ProjectChange,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectChange {
    Archive { force: bool },
    Restore,
    Delete,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChangeArchive {
    pub id: crate::model::WorkspaceId,
    pub expected: crate::model::Rev,
    pub change: ArchiveChange,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArchiveChange {
    Restore { project: crate::model::Rev, repository: Option<crate::model::RepositoryId> },
    Delete,
}
