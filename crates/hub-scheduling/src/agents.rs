use std::sync::Arc;

use protocol::capability::approvals::ApprovalMode;
use protocol::capability::conversation::{Claims, ConversationIds, HistoryFormat};
use protocol::capability::settings::Settings;
use protocol::event::EventBody;
use protocol::model::{AgentConversationId, AgentDescription, AgentKind};
use protocol::prompt::ModelSelection;

/// Those the hub runs.
#[derive(Clone, Debug)]
pub struct Agents(Arc<[AgentDescription]>);

impl Agents {
    pub fn new(described: Arc<[AgentDescription]>) -> Self {
        Self(described)
    }

    pub fn new_conversation_id(&self, agent: AgentKind) -> Option<AgentConversationId> {
        new_conversation_id(&self.describe(agent)?.capabilities.conversation)
    }

    /// With the settings the chat takes on, which plan only if it does in `mode`. `None` if the agent can't take over
    /// a chat, or one in that mode.
    pub fn change(&self, from: AgentKind, to: &ModelSelection, mode: ApprovalMode) -> Option<(EventBody, Settings)> {
        let (old, new) = (self.describe(from)?, self.describe(to.agent)?);
        let history = new.capabilities.conversation.handoff;
        let history = history.filter(|format| matches!(format, HistoryFormat::Messages | HistoryFormat::Text))?;
        let ModelSelection { agent, model, effort, speed } = to.clone();
        let settings = Settings {
            model: Some(model),
            mode: Some(new.mode_for(mode.plan)?),
            effort: Some(effort),
            speed: Some(speed),
            ..Settings::default()
        };
        let (from_name, to_name) = (old.name.clone(), new.name.clone());
        Some((EventBody::AgentChanged { from, to: agent, from_name, to_name, history }, settings))
    }

    /// The mode it starts in if it doesn't offer the chat's, which can be one the agent went into by itself.
    pub fn launch_mode(&self, agent: AgentKind, chat: ApprovalMode) -> ApprovalMode {
        let Some(described) = self.describe(agent) else { return chat };
        if described.modes().contains(&chat) { chat } else { described.default_mode().unwrap_or(chat) }
    }

    pub fn describe(&self, agent: AgentKind) -> Option<&AgentDescription> {
        self.0.iter().find(|described| described.kind == agent)
    }
}

/// Only agents that take a hub-supplied ID need one before their first launch.
pub fn new_conversation_id(claims: &Claims) -> Option<AgentConversationId> {
    (claims.resume?.ids == ConversationIds::Given).then(|| uuid::Uuid::new_v4().to_string().into())
}
