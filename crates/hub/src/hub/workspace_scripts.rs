use protocol::client::machines::SaveWorkspaceScripts;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::model::{Project, ProjectId, Workspace, WorkspaceScripts};

use super::Hub;
use super::repo_source::workspace_env_for;
use crate::store::WorkspacePlacement;

pub(super) fn validate_script(script: &str) -> Result<(), ApiError> {
    if script.contains('\0') || script.len() > 64 * 1024 {
        return Err(ApiError::new(
            ErrorCode::InvalidRequest,
            "Use a script of at most 64 KiB without null characters.",
        ));
    }
    Ok(())
}

impl Hub {
    pub(crate) async fn save_workspace_scripts(&self, request: SaveWorkspaceScripts) -> Result<Project, ApiError> {
        validate_script(&request.scripts.setup)?;
        validate_script(&request.scripts.archive)?;
        let project = request.project.clone();
        if !self.blocking(move |store| store.save_workspace_scripts(&request)).await? {
            return Err(ApiError::new(
                ErrorCode::Conflict,
                "The project changed. Review the current settings and try again.",
            ));
        }
        self.publish_project(&project).await
    }

    pub(super) async fn publish_project(&self, project: &ProjectId) -> Result<Project, ApiError> {
        let id = project.clone();
        let record = self.blocking(move |store| store.get_project(&id)).await?;
        self.notify(HubNotice::Project(record.clone()));
        Ok(record)
    }

    pub(super) async fn workspace_scripts(
        &self,
        workspace: &Workspace,
        placement: &WorkspacePlacement,
    ) -> Result<(WorkspaceScripts, Vec<(String, String)>), ApiError> {
        let id = workspace.project_id.clone();
        let ((name, scripts), hub_id) =
            self.blocking(move |store| Ok((store.workspace_scripts(&id)?, store.hub_id()?))).await?;
        let hub_name = crate::remote::machine::this_machine_name().await;
        let providers = self.providers();
        let provider = &workspace.provider;
        let label = providers
            .settings(provider)
            .label
            .unwrap_or_else(|| if provider.is_local() { "Local".into() } else { provider.to_string() });
        let kind = providers.kinds.get(provider).map_or("", String::as_str);
        let shared = WorkspaceScripts::project_variables(&workspace.project_id, &name, &hub_id, &hub_name);
        let connection = WorkspaceScripts::provider_variables(provider, &label, kind);
        let mut env = workspace_env_for(workspace, placement);
        env.extend(shared.into_iter().chain(connection).map(|(key, value)| (key.to_owned(), value.to_owned())));
        Ok((scripts, env))
    }
}
