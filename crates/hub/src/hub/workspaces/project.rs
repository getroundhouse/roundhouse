use std::sync::Arc;

use protocol::client::records::RepositoryChoice;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Project, ProjectId, RepositoryId, Rev, Workspace, WorkspaceStatus};
use protocol::worker::GitStatus;

use crate::hub::Hub;
use crate::hub::children::{archive_would_lose, would_lose};

impl Hub {
    pub(in crate::hub) async fn check_removal(
        self: &Arc<Self>,
        project: &Project,
        expected: Rev,
        remove: &[RepositoryId],
        additions: &[RepositoryChoice],
        force: bool,
    ) -> Result<(), ApiError> {
        let held = self.project_repositories(&project.id).await?;
        if project.rev != expected
            || remove.is_empty()
            || remove.iter().enumerate().any(|(i, id)| remove[..i].contains(id) || !held.iter().any(|r| r.id == *id))
        {
            return Err(ApiError::new(ErrorCode::Conflict, "The project changed. Check it and try again."));
        }
        if additions
            .iter()
            .any(|r| matches!(r,RepositoryChoice::SetUpFolder {repository: Some(id),..} if remove.contains(id)))
        {
            return Err(ApiError::new(
                ErrorCode::InvalidRequest,
                "A repository cannot be linked and removed together.",
            ));
        }
        if remove.len() == held.len()
            && additions.iter().all(|r| matches!(r, RepositoryChoice::SetUpFolder { repository: Some(_), .. }))
        {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "A project needs at least one repository."));
        }
        self.check_affected(&project.id, Some(remove), force).await?;
        Ok(())
    }

    /// Check for unfinished work before starting on the first workspace. Confirmation applies to
    /// the project as it stands when the person confirms, including workspaces restored since the warning.
    async fn check_affected(
        self: &Arc<Self>,
        project: &ProjectId,
        remove: Option<&[RepositoryId]>,
        force: bool,
    ) -> Result<Vec<Workspace>, ApiError> {
        let affected = self
            .workspace_list(true)
            .await?
            .into_iter()
            .filter(|w| {
                w.project_id == *project
                    && w.status != WorkspaceStatus::Archived
                    && remove.is_none_or(|ids| w.repository_id.as_ref().is_none_or(|id| ids.contains(id)))
            })
            .collect::<Vec<_>>();
        for workspace in &affected {
            if workspace.status != WorkspaceStatus::Ready {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "Wait for the workspace to finish changing and try again.",
                ));
            }
            if !force && self.unfinished(workspace).await? {
                return Err(ApiError::new(ErrorCode::NeedsForce, "This project has unfinished work."));
            }
        }
        Ok(affected)
    }

    async fn unfinished(self: &Arc<Self>, workspace: &Workspace) -> Result<bool, ApiError> {
        let id = workspace.id.clone();
        let (asked, fresh) = (id.clone(), self.schedulers.fresh());
        if !self.blocking(move |store| store.work_at_risk(&asked, &fresh)).await?.is_empty() {
            return Ok(true);
        }
        let link = self.ensure_worker(&id).await?;
        let children = self.children_there(&id, &link).await?;
        let Some(path) = workspace.path.clone() else { return Ok(true) };
        let placement = self.workspace_placement(&workspace.id).await?;
        let checkout = placement.source.checkout();
        let status = link.call(GitStatus { path, archive_checkout: checkout.map(str::to_owned) }).await;
        Ok(archive_would_lose(&status).is_some() || !would_lose(&link, &children, checkout).await.is_empty())
    }

    pub(in crate::hub) async fn archive_affected(
        self: &Arc<Self>,
        project: &ProjectId,
        remove: Option<&[RepositoryId]>,
        force: bool,
    ) -> Result<(), ApiError> {
        for workspace in self.check_affected(project, remove, force).await? {
            self.workspace_archive(workspace.id, force).await?;
        }
        Ok(())
    }
}
