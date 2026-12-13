use protocol::capability::output::TodoList;
use protocol::capability::setup::ToolServerState;
use protocol::model::{ContextUsage, Follow, Observation, ObservationKey, Session, SessionId, WaitRead};

use super::Snapshot;
use super::observed::said;
use crate::prompt_cache::ConversationCache;

impl Snapshot {
    /// `None` until it has said, and while nothing follows the chat.
    pub fn context<'a>(&'a self, session: &'a Session) -> Option<&'a ContextUsage> {
        let key = ObservationKey::SessionContext { session_id: session.id.clone() };
        let Some(Observation::SessionContext { context, .. }) = self.observation(&key) else { return None };
        said(context)
    }

    pub fn goal(&self, session: &Session) -> Option<&protocol::capability::turns::Goal> {
        let key = ObservationKey::SessionGoal { session_id: session.id.clone() };
        let Some(Observation::SessionGoal { goal, .. }) = self.observation(&key) else { return None };
        said(goal)?.as_ref()
    }

    /// `None` when none are recorded, and while nothing follows the chat.
    pub fn todos<'a>(&'a self, session: &'a Session) -> Option<&'a TodoList> {
        let key = ObservationKey::SessionTodos { session_id: session.id.clone() };
        let Some(Observation::SessionTodos { todos, .. }) = self.observation(&key) else { return None };
        said(todos)
    }

    /// `None` until its run has said, for an agent that says nothing of them, while none is running, and while nothing
    /// follows the chat.
    pub(crate) fn tool_servers_said(&self, session: &SessionId) -> Option<&[ToolServerState]> {
        let key = ObservationKey::SessionToolServers { session_id: session.clone() };
        let Some(Observation::SessionToolServers { servers, .. }) = self.observation(&key) else { return None };
        said(servers).map(Vec::as_slice)
    }

    /// Holds nothing until the hub has said.
    pub fn conversation_cache<'a>(&'a self, session: &'a Session) -> ConversationCache<'a> {
        let key = ObservationKey::SessionCache { session_id: session.id.clone() };
        let held = self.observation(&key);
        let cache = if let Some(Observation::SessionCache { cache, .. }) = held { said(cache) } else { None };
        ConversationCache {
            held: cache.and_then(|cache| cache.held.as_ref()),
            worth_telling: cache.is_some_and(|cache| cache.worth_telling),
        }
    }

    /// `None` until the hub has said, while nothing follows its chat, and for one the singular tool started, which
    /// reads nothing.
    pub fn wait_read(&self, wait: &Follow) -> Option<WaitRead> {
        let key = ObservationKey::WaitRead { session_id: wait.session_id.clone(), wait: wait.id.clone() };
        let Some(Observation::WaitRead { read, .. }) = self.observation(&key) else { return None };
        said(read).cloned()
    }
}
