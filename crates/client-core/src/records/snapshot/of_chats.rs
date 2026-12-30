use protocol::capability::output::TodoList;
use protocol::capability::setup::ToolServerState;
use protocol::model::{ChatId, ContextUsage, FollowId, Observation, ObservationKey, WaitRead};

use super::Snapshot;
use super::observed::said;
use crate::prompt_cache::ConversationCache;

impl Snapshot {
    /// `None` until it has said, and while nothing follows the chat.
    pub fn context<'a>(&'a self, chat: &'a ChatId) -> Option<&'a ContextUsage> {
        let key = ObservationKey::ChatContext { chat_id: chat.clone() };
        let Some(Observation::ChatContext { context, .. }) = self.observation(&key) else { return None };
        said(context)
    }

    pub fn goal(&self, chat: &ChatId) -> Option<&protocol::capability::turns::Goal> {
        let key = ObservationKey::ChatGoal { chat_id: chat.clone() };
        let Some(Observation::ChatGoal { goal, .. }) = self.observation(&key) else { return None };
        said(goal)?.as_ref()
    }

    /// `None` when none are recorded, and while nothing follows the chat.
    pub fn todos<'a>(&'a self, chat: &'a ChatId) -> Option<&'a TodoList> {
        let key = ObservationKey::ChatTodos { chat_id: chat.clone() };
        let Some(Observation::ChatTodos { todos, .. }) = self.observation(&key) else { return None };
        said(todos)
    }

    /// `None` until its run has said, for an agent that says nothing of them, while none is running, and while nothing
    /// follows the chat.
    pub(crate) fn tool_servers_said(&self, chat: &ChatId) -> Option<&[ToolServerState]> {
        let key = ObservationKey::ChatToolServers { chat_id: chat.clone() };
        let Some(Observation::ChatToolServers { servers, .. }) = self.observation(&key) else { return None };
        said(servers).map(Vec::as_slice)
    }

    /// Holds nothing until the hub has said.
    pub fn conversation_cache<'a>(&'a self, chat: &'a ChatId) -> ConversationCache<'a> {
        let key = ObservationKey::ChatCache { chat_id: chat.clone() };
        let held = self.observation(&key);
        let cache = if let Some(Observation::ChatCache { cache, .. }) = held { said(cache) } else { None };
        ConversationCache {
            held: cache.and_then(|cache| cache.held.as_ref()),
            worth_telling: cache.is_some_and(|cache| cache.worth_telling),
        }
    }

    /// `None` until the hub has said, while nothing follows its chat, and for one the singular tool started, which
    /// reads nothing.
    pub fn wait_read(&self, chat: &ChatId, wait: &FollowId) -> Option<WaitRead> {
        let key = ObservationKey::WaitRead { chat_id: chat.clone(), wait: wait.clone() };
        let Some(Observation::WaitRead { read, .. }) = self.observation(&key) else { return None };
        said(read).cloned()
    }
}
