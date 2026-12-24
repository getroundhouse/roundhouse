use serde::{Deserialize, Serialize};

use crate::model::{ClientRequestId, CloneSettings, GithubRepositoryId, ProjectId};

/// A single add, in the order shown in the dialog. Sending it again after a timeout or disconnect keeps the same ID.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectAdd {
    #[n(1)]
    pub client_request_id: ClientRequestId,
    #[n(2)]
    pub project: AddTo,
    #[n(3)]
    pub repositories: Vec<RepositoryChoice>,
    /// Absent when the app can't choose folders on this hub. Those clones are managed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub clones: Option<CloneSettings>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AddTo {
    #[n(1)]
    New {
        #[n(1)]
        name: String,
    },
    #[n(2)]
    Existing {
        #[n(1)]
        id: ProjectId,
    },
    #[n(3)]
    Edit {
        #[n(1)]
        id: ProjectId,
        #[n(2)]
        expected: crate::model::Rev,
        #[n(3)]
        remove: Vec<crate::model::RepositoryId>,
        #[n(4)]
        force: bool,
    },
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RepositoryChoice {
    #[n(1)]
    Folder {
        #[n(1)]
        path: String,
    },
    #[n(2)]
    Github {
        #[n(1)]
        id: GithubRepositoryId,
    },
    #[n(3)]
    NewLocal {
        #[n(1)]
        name: String,
    },
    #[n(4)]
    NewGithub {
        #[n(1)]
        create: NewGithub,
    },
    /// An explicit request to initialize a plain folder or link a checkout. An existing row keeps its ID.
    #[n(5)]
    SetUpFolder {
        #[n(1)]
        path: String,
        #[n(2)]
        initialize: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(3)]
        repository: Option<crate::model::RepositoryId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(4)]
        github: Option<GithubTarget>,
    },
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NewGithub {
    #[n(1)]
    pub account: crate::model::GithubAccountId,
    #[n(2)]
    pub repository: crate::model::GithubRepositoryName,
    #[n(3)]
    pub visibility: super::github_repositories::RepositoryVisibility,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GithubTarget {
    #[n(1)]
    New {
        #[n(1)]
        create: NewGithub,
    },
    #[n(2)]
    Existing {
        #[n(1)]
        id: GithubRepositoryId,
    },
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

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ProjectFolder {
    #[n(1)]
    pub path: String,
    #[n(2)]
    pub has_address: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub state: Option<FolderState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub github: Option<crate::model::GithubRepositoryName>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FolderState {
    #[n(1)]
    OutsideGit,
    #[n(2)]
    NoCommits,
    #[n(3)]
    HasCommits,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct ProjectAddition {
    #[n(1)]
    pub steps: Vec<RepositoryStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub added: Option<ProjectId>,
    /// If another row fails, reuse what this attempt has already made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(3)]
    pub prepared: Vec<(usize, RepositoryChoice)>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RepositoryStep {
    #[n(1)]
    Waiting,
    #[n(2)]
    Checking,
    #[n(3)]
    Cloning,
    #[n(4)]
    Ready,
    #[n(5)]
    Failed {
        #[n(1)]
        message: String,
    },
    #[serde(other)]
    #[n(6)]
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
