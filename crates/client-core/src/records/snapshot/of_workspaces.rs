use std::collections::HashMap;

use protocol::model::{Branches, Observation, ObservationKey, SessionId, ToolUseId, Workspace};

use super::Snapshot;
use super::observed::said;
use crate::follows::Subject;

impl Snapshot {
    /// Only the calling chat can match a tool call to the workspace or chat it started.
    pub fn starts(&self, caller: &SessionId) -> Option<&HashMap<ToolUseId, Subject>> {
        self.records.starts.get(caller)
    }

    /// `None` until its worker has said, and while nothing follows the workspace.
    pub fn workspace_branches<'a>(&'a self, workspace: &'a Workspace) -> Option<&'a Branches> {
        let key = ObservationKey::WorkspaceBranches { workspace_id: workspace.id.clone() };
        let Some(Observation::WorkspaceBranches { branches, .. }) = self.observation(&key) else { return None };
        said(branches)
    }

    pub fn worker_build<'a>(&'a self, workspace: &'a Workspace) -> WorkerBuild<'a> {
        let key = ObservationKey::WorkspaceWorkerBuild { workspace_id: workspace.id.clone() };
        let Some(Observation::WorkspaceWorkerBuild { build, .. }) = self.observation(&key) else {
            return WorkerBuild::NotKnown;
        };
        said(build).and_then(|other| other.said.as_deref()).map_or(WorkerBuild::NotKnown, WorkerBuild::Other)
    }

    /// `None` where no release is newer, or the hub doesn't read the update feed, or hasn't yet.
    pub fn release_offered(&self) -> Option<&str> {
        let Some(Observation::ReleaseOffered { offered, .. }) = self.observation(&ObservationKey::ReleaseOffered)
        else {
            return None;
        };
        said(offered)?.version.as_deref()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerBuild<'a> {
    /// Not known, as while no worker is connected, or one of the hub's build is, which the hub doesn't say.
    NotKnown,
    /// The build its worker named, which the hub moves the workspace off once nothing in it is at work.
    Other(&'a str),
}
