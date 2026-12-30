use protocol::capability::conversation::{HistoryItem, Start};
use protocol::model::{AgentConversationId, AgentKind};

use super::agents::Agents;

/// The one conversation a launch can carry on with. Changing agents, or starting afresh, replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub agent: AgentKind,
    /// Chosen by the hub before the first launch, or by the agent as it opens it.
    pub id: Option<AgentConversationId>,
    pub opened: bool,
}

impl Conversation {
    /// `history` is what the chat holds and this conversation doesn't, if it has yet to take a prompt since it replaced
    /// another.
    pub fn start(self, history: Vec<HistoryItem>, agents: &Agents) -> Start {
        let conversation = match self {
            Self { id: Some(conversation), opened: true, .. } if history.is_empty() => {
                return Start::Resume { conversation, history: Vec::new() };
            }
            // It may hold nothing, so the history goes to a new one.
            Self { agent, opened: true, .. } => agents.new_conversation_id(agent),
            Self { id, opened: false, .. } => id,
        };
        if history.is_empty() { Start::New { conversation } } else { Start::Handoff { conversation, history } }
    }
}
