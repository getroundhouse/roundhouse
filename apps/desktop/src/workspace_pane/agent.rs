use gpui_kit::{AnyElement, Context};
use protocol::model::{AgentDescription, AgentKind};

use super::WorkspacePane;

impl WorkspacePane {
    /// `None` with no chat, for a kind this build can't name, and when the hub refused to describe its agents.
    pub(super) fn agent(&self) -> Option<AgentDescription> {
        let kind = self.session()?.agent;
        self.records.snapshot().agents().of(kind).cloned()
    }

    /// The chat's agent for the model picker, with what it offers where the chat runs, for one that discovers its
    /// models. `None` where `agent` is, and also until such an agent has said what it offers there, and once it has
    /// failed to.
    pub(super) fn picker_agent(&self) -> Option<AgentDescription> {
        self.model_lookup.chat_agent(&self.records.snapshot(), self.session()?)
    }

    /// Follows the models of the chat showing. Called whenever which chat shows changes, or what the hub holds does,
    /// such as the chat's login.
    pub(super) fn follow_models(&mut self, again: bool, cx: &mut Context<Self>) {
        let Some(session) = self.session().cloned() else { return };
        let records = self.records.snapshot();
        self.model_lookup.follow_chat(&self.linked, &records, &session, again, cx, |p| &mut p.model_lookup);
    }

    pub(super) fn models_waiting(&self) -> bool {
        self.model_lookup.waiting(&self.records.snapshot())
    }

    pub(super) fn models_status(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.model_lookup.status(&self.records.snapshot(), cx, |p, cx| p.follow_models(true, cx))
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
