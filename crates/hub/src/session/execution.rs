use protocol::model::{AgentKind, AgentSessionId, Session};

use super::ChatSettings;
use crate::store::{FreshConversation, SessionLogin};

/// What the next launch of this chat will use. A worker run can end while the conversation continues.
pub(super) struct Execution {
    pub(super) conversation: AgentConversation,
    pub(super) settings: ChatSettings,
    pub(super) login: SessionLogin,
}

#[derive(Clone)]
pub(super) struct AgentConversation {
    pub(super) agent: AgentKind,
    pub(super) id: Option<AgentSessionId>,
    /// A new conversation can already have a reserved ID.
    pub(super) opened: bool,
}

impl Execution {
    pub(super) fn recorded(chat: &Session, id: Option<AgentSessionId>) -> Self {
        Self {
            conversation: AgentConversation { agent: chat.agent, id, opened: chat.agent_opened == Some(true) },
            settings: ChatSettings::of(chat),
            login: SessionLogin::of_record(chat),
        }
    }

    /// A retry keeps the login. A handoff asks the new agent's account selector again, even on a return.
    pub(super) fn start_fresh(&mut self, fresh: FreshConversation) {
        let agent = match fresh.new_agent {
            Some(agent) => {
                self.login = SessionLogin::NoneYet;
                agent.to
            }
            None => self.conversation.agent,
        };
        self.conversation = AgentConversation { agent, id: fresh.id, opened: false };
    }
}

impl AgentConversation {
    pub(super) fn initialized(&mut self, id: Option<&AgentSessionId>) {
        self.opened = true;
        if let Some(id) = id {
            self.id = Some(id.clone());
        }
    }
}
