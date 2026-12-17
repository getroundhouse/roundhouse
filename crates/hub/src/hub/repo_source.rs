use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ProjectId, ProviderName, RepoUrl, Repository, RepositoryId, Workspace, WorkspaceId};
use protocol::provider::{ClonePersistence, WorkerEnvironment, WorkerFilesystem, WorkerMachines};
use protocol::worker::RepoSource;
use providers::Provider;

use super::Hub;
use crate::error::provider_failed;
use crate::store::WorkspacePlacement;

/// Refuses any unknown axis, so the hub never guesses. On the hub's machine, a checkout is used when the repository has
/// one, so local ignored files and settings come along. On a separate machine, only an address is ever sent.
pub(super) fn resolve_placement(
    repo: &Repository,
    clone: Result<RepoUrl, ApiError>,
    provider_name: &str,
    environment: WorkerEnvironment,
) -> Result<WorkspacePlacement, ApiError> {
    if environment.clones == ClonePersistence::Unknown || environment.machines == WorkerMachines::Unknown {
        return Err(unknown_environment(provider_name));
    }
    let source = match (environment.filesystem, repo.origin.checkout()) {
        (WorkerFilesystem::Hub, Some(path)) => RepoSource::Checkout { path: path.to_owned() },
        (WorkerFilesystem::Hub | WorkerFilesystem::Separate, _) => {
            let url = clone?.as_str().to_owned();
            // Dedicated machines already isolate the clone. Keep the path baked into existing base images.
            if environment.filesystem == WorkerFilesystem::Separate
                && environment.machines == WorkerMachines::PerWorkspace
            {
                RepoSource::Clone { url }
            } else {
                RepoSource::ProjectClone { project_id: repo.project_id.clone(), url }
            }
        }
        (WorkerFilesystem::Unknown, _) => return Err(unknown_environment(provider_name)),
    };
    Ok(WorkspacePlacement { source, environment })
}

/// The variables a workspace's scripts run with, under the names Conductor uses, so scripts written for it work.
/// `CONDUCTOR_ROOT_PATH` is set only for a workspace made from a checkout on the hub's machine, since pointing it at
/// the worktree breaks scripts that copy or symlink from root into `.`.
pub(crate) fn workspace_env_for(workspace: &Workspace, placement: &WorkspacePlacement) -> Vec<(String, String)> {
    let base = workspace.base_ref.as_deref().unwrap_or("main");
    let is_local = match placement.environment.filesystem {
        WorkerFilesystem::Hub => "1",
        WorkerFilesystem::Separate | WorkerFilesystem::Unknown => "0",
    };
    let mut env = vec![
        ("CONDUCTOR_WORKSPACE_NAME".to_string(), workspace.name.clone()),
        ("CONDUCTOR_WORKSPACE_ID".to_string(), workspace.id.to_string()),
        ("CONDUCTOR_DEFAULT_BRANCH".to_string(), base.trim_prefix("origin/").to_string()),
        ("CONDUCTOR_PORT".to_string(), workspace.port_base.to_string()),
        ("CONDUCTOR_IS_LOCAL".to_string(), is_local.to_string()),
    ];
    if let Some(root) = placement.source.checkout() {
        env.push(("CONDUCTOR_ROOT_PATH".to_string(), root.to_owned()));
    }
    if let Some(path) = &workspace.path {
        env.push(("CONDUCTOR_WORKSPACE_PATH".to_string(), path.clone()));
    }
    env
}

fn unknown_environment(provider_name: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Unavailable,
        format!("provider {provider_name} uses a worker environment this hub doesn't know"),
    )
}

impl Hub {
    /// A machine with its own filesystem needs a source for every repository, even when it starts from a
    /// previously built image. A local workspace only needs the checkout or address it will actually use.
    pub(super) async fn workspace_on(
        &self,
        project: &ProjectId,
        chosen: Option<&RepositoryId>,
        provider: &dyn Provider,
    ) -> Result<(Repository, WorkspacePlacement), ApiError> {
        let environment = provider.environment().await.map_err(|e| provider_failed(&e))?;
        let mut repositories = self.project_repositories(project).await?;
        let selected = repositories
            .iter()
            .position(|repo| chosen.is_none_or(|id| *id == repo.id))
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "No such repository in this project."))?;
        let repo = repositories.swap_remove(selected);
        let name = ProviderName::from(provider.name());
        if environment.filesystem == WorkerFilesystem::Separate {
            for other in &repositories {
                self.clone_url_of(other, &name)?;
            }
        }
        let placement = resolve_placement(&repo, self.clone_url_of(&repo, &name), provider.name(), environment)?;
        Ok((repo, placement))
    }

    pub(super) async fn project_repositories(&self, project: &ProjectId) -> Result<Vec<Repository>, ApiError> {
        let mut repositories = self.all_project_repositories(project).await?;
        repositories.retain(|r| !r.detached);
        Ok(repositories)
    }

    pub(super) async fn all_project_repositories(&self, project: &ProjectId) -> Result<Vec<Repository>, ApiError> {
        let project = project.clone();
        self.blocking(move |store| store.repositories_in(&project)).await
    }

    /// The workspace's placement as recorded, without contacting its provider.
    pub(crate) async fn workspace_placement(&self, id: &WorkspaceId) -> Result<WorkspacePlacement, ApiError> {
        let owned = id.clone();
        self.blocking(move |store| store.workspace_placement(&owned)).await
    }

    pub(crate) async fn workspace_env(&self, workspace: &Workspace) -> Result<Vec<(String, String)>, ApiError> {
        let placement = self.workspace_placement(&workspace.id).await?;
        Ok(workspace_env_for(workspace, &placement))
    }
}
