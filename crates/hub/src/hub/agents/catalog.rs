use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{AgentDescription, AgentKind, Refusal};

use super::super::Hub;

impl Hub {
    pub(crate) fn agent_list(&self) -> Vec<AgentDescription> {
        self.agents.clone()
    }

    /// The first described, as client-core picks for a new chat, or Claude, which a hub that describes none refuses.
    pub(in super::super) fn new_chat_kind(&self) -> AgentKind {
        self.agents.first().map_or(AgentKind::Claude, |agent| agent.kind)
    }

    /// Refused in words that say which kinds the hub runs.
    pub(crate) fn agent(&self, kind: AgentKind) -> Result<&AgentDescription, ApiError> {
        let described = self.agents.iter().find(|agent| agent.kind == kind);
        described.ok_or_else(|| {
            let not_run = Refusal::NotRun { asked: kind, runs: self.agents.iter().map(|agent| agent.kind).collect() };
            ApiError::new(ErrorCode::InvalidRequest, not_run.to_string())
        })
    }

    pub(crate) fn offered(&self, kind: AgentKind, settings: &Settings) -> Result<(), ApiError> {
        let not_offered = |e: protocol::model::NotOffered| ApiError::new(ErrorCode::InvalidRequest, e.to_string());
        self.agent(kind)?.takes(settings).map_err(not_offered)
    }

    pub(in super::super) fn compacts(&self, kind: AgentKind) -> Result<(), ApiError> {
        if self.agent(kind)?.compacts() {
            Ok(())
        } else {
            Err(ApiError::new(ErrorCode::InvalidRequest, "this agent doesn't compact when asked"))
        }
    }
}
