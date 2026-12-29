use protocol::client::machines::{SaveFailure, SaveResult, SaveWorkspaceScripts};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{Project, ProjectId, Workspace, WorkspaceScripts};

use super::repo_source::workspace_env_for;
use super::{Edit, Hub};
use crate::store::{Store, WorkspacePlacement};

pub(super) const PROJECT_CHANGED: &str = "The project changed. Review the current settings and try again.";

pub(super) fn validate_script(script: &str) -> Result<(), &'static str> {
    if script.contains('\0') || script.len() > 64 * 1024 {
        return Err("Use a script of at most 64 KiB without null characters.");
    }
    Ok(())
}

impl Edit<'_> {
    pub(crate) async fn save_workspace_scripts(&self, request: SaveWorkspaceScripts) -> rrpc::Result<SaveResult> {
        for script in [&request.scripts.setup, &request.scripts.archive] {
            if let Err(why) = validate_script(script) {
                return Ok(Err(SaveFailure::Invalid(why.into())));
            }
        }
        let Some(project) = self.write(move |tx| Store::save_workspace_scripts(tx, &request)).await? else {
            return Ok(Err(SaveFailure::Conflict(PROJECT_CHANGED.into())));
        };
        self.hub.notify(HubNotice::Project(project));
        Ok(Ok(()))
    }
}

impl Hub {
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
        let hub_name = self.machine_name.read().await;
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
