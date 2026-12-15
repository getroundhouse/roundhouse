use protocol::model::{InstanceId, ProjectId, WorkspaceId};
use tracing::Span;

use crate::spans;

/// What a link's worker is for, which says what the hub sends it and what it does with what the worker sends.
#[derive(Clone, Debug)]
pub(crate) enum Serves {
    /// A workspace of `project`.
    Workspace { id: WorkspaceId, project: ProjectId },
    /// The build of a base image, on a machine no workspace has. Each workspace of the project starts as a copy of
    /// that machine, so its worker is sent no tool server's key, and runs no agent.
    BaseImage { project: ProjectId },
    /// Git for a project being added on the hub machine.
    ProjectGit,
}

impl Serves {
    pub(super) fn workspace(&self) -> Option<&WorkspaceId> {
        match self {
            Self::Workspace { id, .. } => Some(id),
            Self::BaseImage { .. } | Self::ProjectGit => None,
        }
    }

    pub(super) fn span(&self, instance_id: &InstanceId) -> Span {
        match self {
            Self::Workspace { id, .. } => spans::worker(id, instance_id),
            Self::BaseImage { .. } => spans::base_image_worker(instance_id),
            Self::ProjectGit => spans::project_worker(instance_id),
        }
    }
}
