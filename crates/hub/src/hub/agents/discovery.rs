use std::sync::Arc;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, ModelCatalog, Settings};
use protocol::client::agent_catalog::RefreshOutcome;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{
    AccountId, AgentAccount, AgentDescription, AgentKind, AgentSignIn, CliSource, CliVersion, ModelListKey, ModelName,
    ModelService, ProjectId, ProviderName, Refusal, SessionId, WorkspaceId,
};
use protocol::provider::WorkerMachines;
use protocol::worker::preflight::ModelDiscoveryRequest;

use super::super::Hub;
use super::super::observations::ProviderDeclared;
use super::catalog::{ModelSource, leave_out_credit_models};
use super::ephemeral::EphemeralSlot;
use super::lookup;
use crate::incoming::Endpoint;
use crate::session::ChatSettings;
use crate::store::{SessionLogin, Store};

/// Result of probing an agent's credentials and model catalog through preflight or a direct service call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreflightAnswer {
    Found {
        catalog: ModelCatalog,
        /// The worker machine's ambient account identity when no hub login was supplied.
        account: Option<AgentAccount>,
    },
    /// The CLI reported that no ambient credentials are configured on the worker's machine.
    NotLoggedIn,
}

/// Test-only stand-in for ephemeral Worker 7 preflight on an [`InMemoryHub`](crate::InMemoryHub),
/// which has no Iroh worker endpoints.
#[cfg(any(test, feature = "testing"))]
pub type PreflightStandIn = Arc<
    dyn Fn(AgentKind, &ProviderName, Option<&protocol::model::AccountId>) -> Result<PreflightAnswer, ApiError>
        + Send
        + Sync,
>;

/// Where the hub is resolving a discoverable agent's model catalog.
#[derive(Clone, Debug)]
pub(crate) enum ModelContext {
    Project { project: ProjectId, provider: Option<ProviderName> },
    Workspace(WorkspaceId),
    Session(SessionId),
}

impl Hub {
    /// Explicitly starts a refresh of one dynamic catalog entry (e.g. a user clicking Retry).
    pub(crate) async fn refresh_model_catalog(self: &Arc<Self>, key: ModelListKey) -> Result<RefreshOutcome, ApiError> {
        // A login or local CLI change retires the old list under this lock.
        let _observations = self.holding_observations().await;
        if let Err(reason) = self.validate_refresh_key(&key).await? {
            return Ok(RefreshOutcome::Unavailable { reason });
        }
        self.request_model_refresh(key).await
    }

    async fn validate_refresh_key(&self, key: &ModelListKey) -> Result<Result<(), String>, ApiError> {
        let Ok(offer) = self.agent_offer(key.agent()) else {
            return Ok(Err("this hub does not run that agent".into()));
        };
        match key {
            ModelListKey::Static { .. } => Ok(Err("static model lists do not refresh".into())),
            ModelListKey::Direct { agent, service, account } => {
                if !offer.supports_direct(*service) {
                    return Ok(Err("the hub doesn't know this model service".into()));
                }
                let Some(sign_in) = self.account_sign_in_for(account, *agent).await? else {
                    return Ok(Err("that account is no longer connected".into()));
                };
                if offer.direct_service_for(sign_in) != Some(*service) {
                    return Ok(Err("that account does not use this model service".into()));
                }
                Ok(Ok(()))
            }
            ModelListKey::Preflight { agent, provider, account, .. } => {
                if !offer.discovers_models() {
                    return Ok(Err("that agent uses a static model list".into()));
                }
                let Some(configured) = self.providers().get(provider) else {
                    return Ok(Err(format!("provider {provider} isn't set up")));
                };
                if Endpoint::dialed_by(configured.workers_reach()).is_none() {
                    return Ok(Err(format!("provider {provider} cannot run preflight workers")));
                }
                if let Some(reason) = self.preflight_unavailable_reason(*agent, provider, account.as_ref()).await {
                    return Ok(Err(reason));
                }
                if let Some(id) = account {
                    let Some(sign_in) = self.account_sign_in_for(id, *agent).await? else {
                        return Ok(Err("that account is no longer connected".into()));
                    };
                    if offer.direct_service_for(sign_in).is_some() {
                        return Ok(Err("that account uses direct model discovery".into()));
                    }
                }
                if self.preflight_key(*agent, provider.clone(), account.clone()).await? != *key {
                    return Ok(Err("that CLI version is no longer current".into()));
                }
                Ok(Ok(()))
            }
        }
    }

    async fn account_sign_in_for(
        &self,
        id: &AccountId,
        agent: AgentKind,
    ) -> Result<Option<Option<AgentSignIn>>, ApiError> {
        let now = self.now_ms();
        let id = id.clone();
        self.blocking(move |store| {
            Ok(store
                .held_logins(agent)?
                .into_iter()
                .find(|held| held.account == id && held.login.works_at(now))
                .map(|held| held.sign_in))
        })
        .await
    }

    /// Goes at worker protocol 8. A worker on 6 sends separate model and effort inputs.
    pub(in crate::hub) async fn settings_for_start(
        self: &Arc<Self>,
        agent: AgentKind,
        context: ModelContext,
        model: Option<ModelName>,
        effort: Option<Effort>,
        mode: Option<ModeChoice>,
    ) -> Result<Settings, ApiError> {
        self.agent_offer(agent)?;
        let (description, catalog) = self.agent_for(agent, context).await.map_err(|why| {
            let refusal = Refusal::ModelsUnread { agent, why: Some(why.message) };
            ApiError::new(ErrorCode::Unavailable, refusal.to_string())
        })?;
        description
            .settings_for(Some(&catalog), model, effort, mode)
            .map_err(|why| ApiError::new(ErrorCode::InvalidRequest, why.to_string()))
    }

    pub(crate) async fn initial_settings(
        self: &Arc<Self>,
        agent: AgentKind,
        workspace: WorkspaceId,
        chosen: Settings,
    ) -> Result<ChatSettings, ApiError> {
        ChatSettings::keeps(&chosen)?;
        let (description, catalog) = self.agent_for(agent, ModelContext::Workspace(workspace)).await?;
        let mut defaults = description.defaults(Some(&catalog));
        if let Some(model) = &chosen.model {
            defaults.effort = Some(catalog.effort_for_choice(model, None));
        }
        let settings = ChatSettings::named(defaults)?.changed(&chosen);
        description
            .takes(Some(&catalog), &settings.settings())
            .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
        Ok(settings)
    }

    /// The description and model catalog of `agent` for `context`. Static agents answer at once; discoverable agents
    /// wait on or start the catalog for the resolved login and provider.
    pub(crate) async fn agent_for(
        self: &Arc<Self>,
        agent: AgentKind,
        context: ModelContext,
    ) -> Result<(AgentDescription, ModelCatalog), ApiError> {
        let offer = self.agent_offer(agent)?.clone();
        if let ModelSource::Static(catalog) = offer.models {
            return Ok((offer.description, catalog));
        }
        let observations = self.holding_observations().await;
        let key = self.model_lookup(agent, context).await?;
        let mut catalog = self.model_catalog(key.clone(), observations).await?;
        if !self.blocking(Store::usage_credit_models).await? {
            leave_out_credit_models(&mut catalog, &key, &self.blocking(Store::ambient_logins).await?);
        }
        if catalog.offered.is_empty() {
            return Err(ApiError::new(ErrorCode::Unavailable, "the agent offered no models for this login"));
        }
        Ok((offer.description, catalog))
    }

    pub(super) async fn model_lookup(&self, agent: AgentKind, context: ModelContext) -> Result<ModelListKey, ApiError> {
        let (project, provider, on) = match context {
            ModelContext::Project { project, provider } => (Some(project), provider, SessionLogin::NoneYet),
            ModelContext::Workspace(id) => {
                let workspace = self.workspace(&id).await?;
                (Some(workspace.project_id), Some(workspace.provider), SessionLogin::NoneYet)
            }
            ModelContext::Session(id) => {
                let session = self.session_get(id).await?;
                if session.agent != agent {
                    return Err(ApiError::new(ErrorCode::InvalidRequest, "the chat runs a different agent"));
                }
                let workspace = self.workspace(&session.workspace_id).await?;
                (Some(workspace.project_id), Some(workspace.provider), SessionLogin::of_record(&session))
            }
        };
        let selected = self.selected_login(agent, on).await?;
        let offer = self.agent_offer(agent)?;
        if let Some(login) = &selected
            && let Some(service) = offer.direct_service_for(login.sign_in)
        {
            return Ok(ModelListKey::Direct { agent, service, account: login.account.clone() });
        }

        let provider = if let Some(provider) = provider {
            provider
        } else {
            let id = project.ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "no provider named"))?;
            let record = self.blocking(move |store| store.get_project(&id)).await?;
            self.providers().for_project(&record, None)?.0.clone()
        };
        let account = selected.map(|login| login.account);
        if let Some(reason) = self.preflight_unavailable_reason(agent, &provider, account.as_ref()).await {
            return Err(ApiError::new(ErrorCode::Unavailable, reason));
        }
        self.preflight_key(agent, provider, account).await
    }

    /// Key for a worker preflight lookup, including the managed CLI version whenever `CliSource::Managed` is active.
    pub(super) async fn preflight_key(
        &self,
        agent: AgentKind,
        provider: ProviderName,
        account: Option<AccountId>,
    ) -> Result<ModelListKey, ApiError> {
        let cli_source = self.cli_source_for(agent, &provider).await?;
        let cli_version = (cli_source == CliSource::Managed)
            .then(|| {
                self.agent_offer(agent)
                    .ok()
                    .and_then(|offer| offer.description.managed_version.as_deref())
                    .map(CliVersion::new)
            })
            .flatten();
        Ok(ModelListKey::Preflight { agent, provider, account, cli_version })
    }

    /// Blank non-local per-workspace sandboxes carry no ambient machine login, so ambient preflight cannot succeed
    /// there for any agent.
    pub(super) async fn preflight_unavailable_reason(
        &self,
        agent: AgentKind,
        provider: &ProviderName,
        account: Option<&AccountId>,
    ) -> Option<String> {
        if account.is_none() && !provider.is_local() && self.uses_per_workspace_machines(provider).await {
            Some(self.per_workspace_ambient_reason(agent, provider))
        } else {
            None
        }
    }

    pub(super) fn per_workspace_ambient_reason(&self, agent: AgentKind, provider: &ProviderName) -> String {
        let offer = self.agent_offer(agent).ok();
        let name = offer.map_or(agent.as_str(), |offer| offer.description.name.as_str());
        let supports_hub_login =
            offer.is_some_and(|offer| offer.description.login.is_some() || offer.description.sign_in.is_some());
        if supports_hub_login {
            format!("{name} needs a connected account to run on {provider}")
        } else {
            format!("{name} needs a login on the machine running it")
        }
    }

    pub(super) fn not_logged_in_reason(&self, agent: AgentKind, provider: &ProviderName) -> String {
        let name = self.agent_offer(agent).map_or(agent.as_str(), |offer| offer.description.name.as_str());
        if provider.is_local() {
            format!("{name} is not signed in on this machine")
        } else {
            format!("{name} is not signed in on {provider}")
        }
    }

    async fn cli_source_for(&self, agent: AgentKind, provider: &ProviderName) -> Result<CliSource, ApiError> {
        if provider.is_local() {
            self.blocking(move |store| store.cli_source(agent)).await
        } else {
            Ok(CliSource::Managed)
        }
    }

    pub(super) async fn uses_per_workspace_machines(&self, provider: &ProviderName) -> bool {
        if let Some(declared) = self.observation_value::<ProviderDeclared>(provider) {
            return declared.environment.machines == WorkerMachines::PerWorkspace;
        }
        let providers = self.providers();
        if let Some(program) = providers.program(provider) {
            return program
                .state()
                .borrow()
                .declared
                .as_ref()
                .is_some_and(|declared| declared.environment.machines == WorkerMachines::PerWorkspace);
        }
        let Some(configured) = providers.get(provider) else { return false };
        configured.environment().await.is_ok_and(|env| env.machines == WorkerMachines::PerWorkspace)
    }

    pub(super) async fn look_up_models(
        self: &Arc<Self>,
        key: &ModelListKey,
        slot: &EphemeralSlot,
    ) -> Result<PreflightAnswer, ApiError> {
        match key {
            ModelListKey::Static { agent } => self
                .agent_offer(*agent)?
                .static_catalog()
                .cloned()
                .map(|catalog| PreflightAnswer::Found { catalog, account: None })
                .ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "that agent has no static model list")),
            ModelListKey::Direct { service, account, .. } => self
                .direct_models(*service, account.clone())
                .await
                .map(|catalog| PreflightAnswer::Found { catalog, account: None }),
            ModelListKey::Preflight { agent, provider, account, cli_version } => {
                if let Some(reason) = self.preflight_unavailable_reason(*agent, provider, account.as_ref()).await {
                    return Err(ApiError::new(ErrorCode::Unavailable, reason));
                }
                #[cfg(any(test, feature = "testing"))]
                {
                    let stand_in = self.preflight_stand_in.lock().clone();
                    if let Some(hook) = stand_in {
                        let (agent, provider, account) = (*agent, provider.clone(), account.clone());
                        return tokio::task::spawn_blocking(move || hook(agent, &provider, account.as_ref()))
                            .await
                            .map_err(|e| {
                                ApiError::new(ErrorCode::Worker, format!("preflight stand-in failed: {e}"))
                            })?;
                    }
                }
                let cli_source = self.cli_source_for(*agent, provider).await?;
                let on = account.clone().map_or(SessionLogin::Ambient, SessionLogin::Hub);
                let login = self.login_for(*agent, on).await?.map(|handed| handed.login);
                let timeout_ms = u64::try_from(lookup::PREFLIGHT_TIMEOUT.as_millis()).unwrap_or(u64::MAX);
                let request = ModelDiscoveryRequest { agent: *agent, cli_source, login, timeout_ms };
                self.preflight_models_v7(provider, request, cli_version.as_ref(), slot).await
            }
        }
    }

    async fn direct_models(
        self: &Arc<Self>,
        service: ModelService,
        account: AccountId,
    ) -> Result<ModelCatalog, ApiError> {
        match service {
            ModelService::OpenAi => self.chatgpt_models(account).await,
            ModelService::Unknown => {
                Err(ApiError::new(ErrorCode::Unavailable, "the hub doesn't know this model service"))
            }
        }
    }
}
