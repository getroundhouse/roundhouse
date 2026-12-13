use std::sync::Arc;

use protocol::capability::settings::{ModelCatalog, Settings};
use protocol::client::{ApiError, ErrorCode, admin};
use protocol::model::{AgentDescription, AgentKind, ModelList, ModelListKey, WorkspaceId};

use super::super::Hub;
use super::model_lists::Lookup;
use crate::session::ChatSettings;
use crate::store::SessionLogin;

impl Hub {
    pub(crate) async fn models_for(self: &Arc<Self>, asked: admin::ModelsFor) -> Result<ModelList, ApiError> {
        if !self.agent(asked.agent)?.discovers_models() {
            let message = "this agent's description says what it offers";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        let lookup = self.model_lookup(asked.agent, asked.target).await?;
        self.ensure_model_list(lookup, asked.again).await
    }

    pub(crate) async fn initial_settings(
        self: &Arc<Self>,
        agent: AgentKind,
        workspace: WorkspaceId,
        chosen: Settings,
    ) -> Result<ChatSettings, ApiError> {
        ChatSettings::keeps(&chosen)?;
        let description = self.agent_for(agent, admin::ModelTarget::Workspace(workspace)).await?;
        let mut defaults = description.defaults();
        if let Some(model) = &chosen.model {
            defaults.effort = Some(description.effort_for_choice(model, None));
        }
        let settings = ChatSettings::named(defaults)?.changed(&chosen);
        description.takes(&settings.settings()).map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        Ok(settings)
    }

    /// The description of `agent` for `target`, with, for an agent that discovers its own models, those the hub holds
    /// for there, once the agent has said them.
    pub(crate) async fn agent_for(
        self: &Arc<Self>,
        agent: AgentKind,
        target: admin::ModelTarget,
    ) -> Result<AgentDescription, ApiError> {
        let description = self.agent(agent)?.clone();
        if !description.discovers_models() {
            return Ok(description);
        }
        let catalog = self.model_catalog(self.model_lookup(agent, target).await?).await?;
        if catalog.offered.is_empty() {
            return Err(ApiError::new(ErrorCode::Unavailable, "the agent offered no models for this login"));
        }
        Ok(description.with_catalog(catalog))
    }

    async fn model_lookup(self: &Arc<Self>, agent: AgentKind, target: admin::ModelTarget) -> Result<Lookup, ApiError> {
        let (project, chosen, provider, on) = match target {
            admin::ModelTarget::Project(project) => {
                let (provider, _) = self.providers.for_new_workspace()?;
                (project, None, provider.clone(), SessionLogin::NoneYet)
            }
            admin::ModelTarget::Repository { project, repository } => {
                let (provider, _) = self.providers.for_new_workspace()?;
                (project, Some(repository), provider.clone(), SessionLogin::NoneYet)
            }
            admin::ModelTarget::Workspace(id) => {
                let workspace = self.workspace(&id).await?;
                (workspace.project_id, workspace.repository_id, workspace.provider, SessionLogin::NoneYet)
            }
            admin::ModelTarget::Session(id) => {
                let session = self.session_get(id).await?;
                if session.agent != agent {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "the chat runs a different agent"));
                }
                let workspace = self.workspace(&session.workspace_id).await?;
                (workspace.project_id, workspace.repository_id, workspace.provider, SessionLogin::of_record(&session))
            }
        };
        let repository = self.blocking({
            let project = project.clone();
            move |store| store.repository_in(&project, chosen.as_ref())
        });
        let repository = repository.await?;
        let origin = repository.origin;
        let repository = Some(repository.id);
        let account = self.login_for(agent, on).await?.map(|handed| handed.account);
        let key = ModelListKey { agent, project, repository, provider, account, cli_version: None };
        Ok(Lookup { key, origin })
    }

    pub(super) async fn look_up_models(&self, lookup: &Lookup) -> Result<ModelCatalog, ApiError> {
        let Lookup { key, origin } = lookup;
        let unavailable = || ApiError::new(ErrorCode::Unavailable, format!("provider {} isn't set up", key.provider));
        let provider = self.providers.get(&key.provider).ok_or_else(unavailable)?;
        let on = key.account.clone().map_or(SessionLogin::Ambient, SessionLogin::Hub);
        let login = self.login_for(key.agent, on).await?.map(|handed| handed.login);
        self.model_preflight.models(provider.as_ref(), origin.clone(), key.agent, login).await
    }
}
