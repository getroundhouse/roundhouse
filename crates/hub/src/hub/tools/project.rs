//! The project of a chat's workspace, which its agent reads with `get_project`.

use protocol::client::ApiError;
use protocol::model::WorkspaceId;
use protocol::worker::{ProjectRead, RepositoryRead};

use super::super::Hub;

impl Hub {
    /// Each repository by its name, with what GitHub calls it, and not its address, which is often a folder on the
    /// hub's machine.
    pub(super) async fn project_for_agent(&self, workspace_id: &WorkspaceId) -> Result<ProjectRead, ApiError> {
        let workspace = self.workspace(workspace_id).await?;
        let own = self.repo_of(&workspace).await?.id;
        let id = workspace.project_id.clone();
        let project = self.blocking(move |store| store.get_project(&id)).await?;
        let repositories = self.project_repositories(&project.id).await?;
        let repositories = repositories
            .iter()
            .map(|repo| RepositoryRead {
                name: repo.name.clone(),
                github: self.github_name_of(repo),
                asking: repo.id == own,
            })
            .collect();
        Ok(ProjectRead { name: project.name, repositories })
    }
}
