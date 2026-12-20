use gpui_kit::{AnyElement, Context};
use protocol::capability::settings::ModelCatalog;
use protocol::client::agent_catalog::Resolved;
use protocol::model::{AgentDescription, AgentKind};

use super::WorkspacePane;

impl WorkspacePane {
    /// `None` with no chat, for a kind this build can't name, and when the hub refused to describe its agents.
    pub(super) fn agent(&self) -> Option<AgentDescription> {
        let kind = self.session()?.agent;
        self.records.snapshot().agents().of(kind).cloned()
    }

    /// The active model catalog for the shown chat, or `None` while loading, failed, or unavailable.
    pub(super) fn picker_models(&self) -> Option<ModelCatalog> {
        let session = self.session()?;
        let catalog = self.model_lookup.catalog().ok()??;
        match catalog.for_composer(session, &self.workspace().provider) {
            Resolved::Ready { models, .. } => Some(models.clone()),
            Resolved::Loading { .. }
            | Resolved::Failed { .. }
            | Resolved::Empty { .. }
            | Resolved::Unavailable { .. }
            | Resolved::Missing => None,
        }
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        self.model_lookup.status_for_session(&self.linked, session, &self.workspace().provider, cx)
    }

    /// One without a description isn't asked, since it may not.
    pub(super) fn compacts(&self) -> bool {
        self.session().and_then(|s| s.agent_capabilities.as_ref()).map_or_else(
            || self.agent().is_some_and(|agent| agent.compacts()),
            |run| run.claims.context.compaction.is_some(),
        )
    }

    pub(super) fn new_chat_agent(&self) -> AgentKind {
        self.records.snapshot().agents().for_new_chat()
    }

    /// It changes only with a new connection.
    pub(super) fn pass_on_agents(&self, cx: &mut Context<Self>) {
        let held = self.records.snapshot();
        for session in self.sessions() {
            if let Some((transcript, _)) = self.chats.get(&session.id).and_then(|chat| chat.transcript.as_ref()) {
                let agent = held.agents().of(session.agent);
                transcript.update(cx, |t, cx| t.set_agent(agent, cx));
            }
        }
    }
}
