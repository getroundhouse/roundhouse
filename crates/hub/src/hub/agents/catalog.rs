use protocol::capability::settings::{ModelCatalog, Settings};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentDescription, AgentKind, AgentSignIn, ModelListKey, ModelService, Refusal};

use super::super::Hub;
use crate::store::AmbientLogins;

/// How the hub obtains the model catalog for an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelSource {
    /// Compiled-in catalog, served directly as `ModelListKey::Static { agent }`.
    Static(ModelCatalog),
    /// Discovered at runtime from a live service or ephemeral worker preflight.
    Discoverable { direct: Option<ModelService> },
}

/// Leaves out what the login's plan runs only on usage credits. Pickers and levels skip what isn't offered, so this
/// also decides what they choose. Only a machine's own login says its plan, so any other keeps every model.
pub(super) fn leave_out_credit_models(catalog: &mut ModelCatalog, key: &ModelListKey, logins: &AmbientLogins) {
    let ModelListKey::Preflight { agent, provider, account: None, .. } = key else { return };
    let login = logins.get(&(provider.clone(), *agent));
    if let Some(plan) = login.and_then(|login| login.plan.as_ref()) {
        catalog.offered.retain(|offer| !offer.credit_plans.contains(plan));
    }
}

/// An agent the hub runs, pairing its client-facing description with how its model catalog is sourced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentOffer {
    pub description: AgentDescription,
    pub models: ModelSource,
}

impl AgentOffer {
    #[must_use]
    pub fn static_models(description: AgentDescription, catalog: ModelCatalog) -> Self {
        Self { description, models: ModelSource::Static(catalog) }
    }

    #[must_use]
    pub fn discoverable(description: AgentDescription, direct: Option<ModelService>) -> Self {
        Self { description, models: ModelSource::Discoverable { direct } }
    }

    #[must_use]
    pub fn kind(&self) -> AgentKind {
        self.description.kind
    }

    #[must_use]
    pub fn discovers_models(&self) -> bool {
        matches!(self.models, ModelSource::Discoverable { .. })
    }

    #[must_use]
    pub fn static_catalog(&self) -> Option<&ModelCatalog> {
        match &self.models {
            ModelSource::Static(catalog) => Some(catalog),
            ModelSource::Discoverable { .. } => None,
        }
    }

    #[must_use]
    pub fn direct_service(&self) -> Option<ModelService> {
        match self.models {
            ModelSource::Discoverable { direct } => direct,
            ModelSource::Static(_) => None,
        }
    }

    /// Whether this hub can refresh a `ModelListKey::Direct` entry for `service` on this agent.
    #[must_use]
    pub fn supports_direct(&self, service: ModelService) -> bool {
        self.direct_service() == Some(service) && direct_sign_in(service).is_some()
    }

    /// The live model service to query directly when `sign_in` grants access to it.
    #[must_use]
    pub fn direct_service_for(&self, sign_in: Option<AgentSignIn>) -> Option<ModelService> {
        let service = self.direct_service()?;
        let required = direct_sign_in(service)?;
        (sign_in == Some(required)).then_some(service)
    }
}

/// Which sign-in kind authorizes direct catalog calls to `service`, or `None` if this hub cannot call it.
fn direct_sign_in(service: ModelService) -> Option<AgentSignIn> {
    match service {
        ModelService::OpenAi => Some(AgentSignIn::ChatGpt),
        ModelService::Unknown => None,
    }
}

impl Hub {
    pub(crate) fn agent_list(&self) -> Vec<AgentDescription> {
        self.agents.iter().map(|offer| offer.description.clone()).collect()
    }

    /// The first described, as client-core picks for a new chat, or Claude, which a hub that describes none refuses.
    pub(in super::super) fn new_chat_kind(&self) -> AgentKind {
        self.agents.first().map_or(AgentKind::Claude, AgentOffer::kind)
    }

    /// Refused in words that say which kinds the hub runs.
    pub(crate) fn agent_offer(&self, kind: AgentKind) -> Result<&AgentOffer, ApiError> {
        let described = self.agents.iter().find(|offer| offer.kind() == kind);
        described.ok_or_else(|| {
            let not_run = Refusal::NotRun { asked: kind, runs: self.agents.iter().map(AgentOffer::kind).collect() };
            ApiError::new(ErrorCode::InvalidRequest, not_run.to_string())
        })
    }

    /// Refused in words that say which kinds the hub runs.
    pub(crate) fn agent(&self, kind: AgentKind) -> Result<&AgentDescription, ApiError> {
        self.agent_offer(kind).map(|offer| &offer.description)
    }

    pub(crate) fn offered(&self, kind: AgentKind, settings: &Settings) -> Result<(), ApiError> {
        let not_offered = |e: protocol::model::NotOffered| ApiError::new(ErrorCode::InvalidRequest, e.to_string());
        let offer = self.agent_offer(kind)?;
        offer.description.takes(offer.static_catalog(), settings).map_err(not_offered)
    }

    pub(in super::super) fn compacts(&self, kind: AgentKind) -> Result<(), ApiError> {
        if self.agent(kind)?.compacts() {
            Ok(())
        } else {
            Err(ApiError::new(ErrorCode::InvalidRequest, "this agent doesn't compact when asked"))
        }
    }
}
