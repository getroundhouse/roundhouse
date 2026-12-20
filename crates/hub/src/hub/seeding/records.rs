//! Records a test chooses the ID and times of, written as they're given and told of as the hub tells of each.

use protocol::client::{ApiError, HubNotice};
use protocol::model::{DiffComment, Project, Proposal, ProposalRevision, Workspace};

use super::super::Hub;
use super::super::workspaces::name_taken;
use crate::store::{Made, WorkspacePlacement};

impl Hub {
    pub fn seed_project(&self, project: &Project) -> Result<Project, ApiError> {
        let stored = self.store.seed_project(project)?;
        self.notify(HubNotice::Repository(self.store.repository_in(&project.id, None)?));
        self.notify(HubNotice::Project(stored.clone()));
        Ok(stored)
    }

    pub fn seed_workspace(&self, workspace: &Workspace, placement: &WorkspacePlacement) -> Result<Workspace, ApiError> {
        match self.store.insert_workspace(workspace, placement, None)? {
            Some(Made::New(made)) => {
                self.notify(HubNotice::Workspace(made.clone()));
                Ok(made)
            }
            Some(Made::Earlier(made)) => Ok(made),
            None => Err(name_taken(&workspace.name, &self.store.get_project(&workspace.project_id)?)),
        }
    }

    /// Writes every column of the workspace's record as it's given.
    pub async fn seed_workspace_update(&self, workspace: &Workspace) -> Result<Workspace, ApiError> {
        let writing = workspace.clone();
        let updated = self.blocking(move |store| store.seed_update_workspace(&writing)).await?;
        self.announce_workspace(&updated.id).await;
        Ok(updated)
    }

    pub fn seed_comment(&self, comment: &DiffComment) -> Result<DiffComment, ApiError> {
        let added = self.store.add_comment(comment, None)?;
        Ok(self.told_of_comment_added(added))
    }

    /// Writes the proposal with each of `revisions`, or with only its current one if there are none.
    pub fn seed_proposal(&self, proposal: &Proposal, revisions: &[ProposalRevision]) -> Result<Proposal, ApiError> {
        let stored = self.store.seed_proposal_revisions(proposal, revisions)?;
        self.notify(HubNotice::Proposal(stored.clone()));
        Ok(stored)
    }
}
