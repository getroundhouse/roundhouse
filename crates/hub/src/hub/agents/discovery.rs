use std::sync::Arc;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, ModelCatalog, Models, Settings};
use protocol::client::{ApiError, ErrorCode, admin};
use protocol::model::{
    AgentDescription, AgentKind, AgentSignIn, ModelList, ModelListKey, ModelName, ModelService, Refusal, WorkspaceId,
};

use super::super::Hub;
use crate::logins::Selected;
use crate::session::ChatSettings;
use crate::store::SessionLogin;

impl Hub {
    pub(crate) async fn models_for(self: &Arc<Self>, asked: admin::ModelsFor) -> Result<ModelList, ApiError> {
        if !self.agent(asked.agent)?.discovers_models() {
            let message = "this agent's description says what it offers";
            return Err(ApiError::new(ErrorCode::InvalidRequest, message));
        }
        // A login or local CLI change retires the old list under this lock.
        let _observations = self.holding_observations().await;
        let lookup = self.model_lookup(asked.agent, asked.target).await?;
        self.ensure_model_list(lookup, asked.again).await
    }

    /// Both ways an agent can start a chat accept the same choices and explain refusals in the same words.
    pub(in crate::hub) async fn settings_for_start(
        self: &Arc<Self>,
        agent: AgentKind,
        target: admin::ModelTarget,
        model: Option<ModelName>,
        effort: Option<Effort>,
        mode: Option<ModeChoice>,
    ) -> Result<Settings, ApiError> {
        self.agent(agent)?;
        let description = self.agent_for(agent, target).await.map_err(|why| {
            let refusal = Refusal::ModelsUnread { agent, why: Some(why.message) };
            ApiError::new(ErrorCode::Unavailable, refusal.to_string())
        })?;
        description
            .settings_for(model, effort, mode)
            .map_err(|why| ApiError::new(ErrorCode::InvalidRequest, why.to_string()))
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
        let observations = self.holding_observations().await;
        let catalog = self.model_catalog(self.model_lookup(agent, target).await?, observations).await?;
        if catalog.offered.is_empty() {
            return Err(ApiError::new(ErrorCode::Unavailable, "the agent offered no models for this login"));
        }
        Ok(description.with_catalog(catalog))
    }

    async fn model_lookup(&self, agent: AgentKind, target: admin::ModelTarget) -> Result<ModelListKey, ApiError> {
        let (project, chosen, provider, on) = match target {
            admin::ModelTarget::Project(project) => (project, None, None, SessionLogin::NoneYet),
            admin::ModelTarget::Repository { project, repository } => {
                (project, Some(repository), None, SessionLogin::NoneYet)
            }
            admin::ModelTarget::Workspace(id) => {
                let workspace = self.workspace(&id).await?;
                (workspace.project_id, workspace.repository_id, Some(workspace.provider), SessionLogin::NoneYet)
            }
            admin::ModelTarget::Session(id) => {
                let session = self.session_get(id).await?;
                if session.agent != agent {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "the chat runs a different agent"));
                }
                let workspace = self.workspace(&session.workspace_id).await?;
                (
                    workspace.project_id,
                    workspace.repository_id,
                    Some(workspace.provider),
                    SessionLogin::of_record(&session),
                )
            }
        };
        let selected = self.selected_login(agent, on).await?;
        let models = &self.agent(agent)?.capabilities.settings.models;
        if let (
            Some(Models::Discoverable { direct: Some(service @ ModelService::OpenAi) }),
            Some(Selected { account, sign_in: Some(AgentSignIn::ChatGpt) }),
        ) = (models, &selected)
        {
            return Ok(ModelListKey::Direct { agent, service: *service, account: account.clone() });
        }

        let provider = if let Some(provider) = provider {
            provider
        } else {
            let id = project.clone();
            let record = self.blocking(move |store| store.get_project(&id)).await?;
            self.providers().for_project(&record, None)?.0.clone()
        };
        let id = project.clone();
        let repository = self.blocking(move |store| store.repository_in(&id, chosen.as_ref())).await?;
        let account = selected.map(|login| login.account);
        Ok(ModelListKey::Preflight {
            agent,
            project,
            repository: Some(repository.id),
            provider,
            account,
            cli_version: None,
        })
    }

    pub(super) async fn look_up_models(self: &Arc<Self>, key: &ModelListKey) -> Result<ModelCatalog, ApiError> {
        match key {
            ModelListKey::Direct { service: ModelService::OpenAi, account, .. } => {
                self.chatgpt_models(account.clone()).await
            }
            ModelListKey::Direct { service: ModelService::Unknown, .. } => {
                Err(ApiError::new(ErrorCode::Unavailable, "the hub doesn't know this model service"))
            }
            ModelListKey::Preflight { agent, project, repository, provider, account, .. } => {
                let unavailable = || ApiError::new(ErrorCode::Unavailable, format!("provider {provider} isn't set up"));
                let providers = self.providers();
                if !providers.available(provider, project) {
                    return Err(unavailable());
                }
                let kind = *agent;
                let cli_source = if provider.is_local() {
                    self.blocking(move |store| store.cli_source(kind)).await?
                } else {
                    protocol::model::CliSource::Managed
                };
                let provider = providers.get(provider).ok_or_else(unavailable)?;
                let (project, repository) = (project.clone(), repository.clone());
                let repo = self.blocking(move |store| store.repository_in(&project, repository.as_ref())).await?;
                let on = account.clone().map_or(SessionLogin::Ambient, SessionLogin::Hub);
                let login = self.login_for(*agent, on).await?.map(|handed| handed.login);
                self.model_preflight.models(provider.as_ref(), repo.origin, *agent, login, cli_source).await
            }
        }
    }
}
