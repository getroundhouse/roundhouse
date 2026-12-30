use protocol::client::chat_controls::{ChatControlState, ChatStatus};
use protocol::model::PromptCache;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversationCache<'a> {
    /// `None` where it holds none of the conversation, as after a compaction, or until the agent has said.
    pub held: Option<&'a PromptCache>,
    /// The context holds at least [`protocol::model::CACHE_WORTH_TELLING_TOKENS`].
    pub worth_telling: bool,
}

/// The agent keeps the cache warm while it works. It can expire while waiting for approval.
pub fn idle_cache<'a>(chat: &ChatControlState, cache: ConversationCache<'a>) -> Option<&'a PromptCache> {
    let can_expire = match chat.activity.status {
        ChatStatus::Idle
        | ChatStatus::WaitingApproval
        | ChatStatus::Failed
        | ChatStatus::Stopped
        | ChatStatus::Stopping(true) => true,
        ChatStatus::Preparing | ChatStatus::Starting | ChatStatus::Working | ChatStatus::Stopping(false) => false,
    };
    cache.held.filter(|_| can_expire)
}

pub fn cache_worth_telling<'a>(
    chat: &ChatControlState,
    meta: &protocol::client::chats::ChatMeta,
    cache: ConversationCache<'a>,
) -> Option<&'a PromptCache> {
    idle_cache(chat, cache).filter(|_| cache.worth_telling && meta.is_open())
}

#[cfg(test)]
mod tests {
    use protocol::client::chat_controls::{ChatControlState, ChatStatus};
    use protocol::model::{
        CACHE_WORTH_TELLING_TOKENS, CacheTtl, ContextUsage, ConversationCache, Observation, Observed, PromptCache, Rev,
    };

    use super::{cache_worth_telling, idle_cache};
    use crate::records::HubRecords;

    fn chat(status: ChatStatus, used_tokens: u64) -> (ChatControlState, Observation) {
        let context = ContextUsage {
            used_tokens,
            max_tokens: 1_000_000,
            model_tokens: None,
            max_set_by: None,
            parts: Vec::new(),
        };
        let mut chat = protocol::fixtures::open_chat("s");
        chat.activity.status = status;
        let held = PromptCache { used_at_ms: 0, ttl: CacheTtl::OneHour, model: None, tokens: 0 };
        let cache = Observed::AsOf { value: ConversationCache::worked_out(Some(held), Some(&context)), as_of_ms: 1 };
        (chat.clone(), Observation::ChatCache { chat_id: chat.id, cache, rev: Rev::new(2) })
    }

    fn told((chat, cache): &(ChatControlState, Observation)) -> (bool, bool) {
        check(chat, cache, &protocol::fixtures::chat_meta("s"))
    }

    fn check(chat: &ChatControlState, cache: &Observation, meta: &protocol::client::chats::ChatMeta) -> (bool, bool) {
        let mut held = HubRecords::default();
        held.want_chat(&chat.id);
        held.related(&std::sync::Arc::new(protocol::client::related_records::Snapshot {
            chat_id: chat.id.clone(),
            observations: vec![cache.clone().try_into().unwrap()],
            rev: Rev::new(3),
            subagents: vec![],
            open_questions: vec![],
            proposals: vec![],
            replies_heard: vec![],
            starts: vec![],
        }));
        let snapshot = held.snapshot();
        let cache = snapshot.conversation_cache(&chat.id);
        (idle_cache(chat, cache).is_some(), cache_worth_telling(chat, meta, cache).is_some())
    }

    #[test]
    fn a_cache_is_worth_telling_of_once_the_context_is_big_enough_and_the_agent_isnt_working() {
        assert_eq!(told(&chat(ChatStatus::Idle, CACHE_WORTH_TELLING_TOKENS)), (true, true));
        assert_eq!(told(&chat(ChatStatus::WaitingApproval, 313_500)), (true, true), "it can expire while it waits");
        assert_eq!(told(&chat(ChatStatus::Idle, CACHE_WORTH_TELLING_TOKENS - 1)), (true, false));
        assert_eq!(told(&chat(ChatStatus::Working, 313_500)), (false, false), "each request keeps it warm");
        let (open, cache) = chat(ChatStatus::Idle, 313_500);
        let closed = protocol::client::chats::ChatMeta { closed_at_ms: Some(1), ..protocol::fixtures::chat_meta("s") };
        assert_eq!(check(&open, &cache, &closed), (true, false), "nobody will send a closed chat anything");
    }

    #[test]
    fn the_turns_card_says_what_the_cache_holds_whatever_the_size_but_not_while_the_agent_works() {
        assert!(told(&chat(ChatStatus::Idle, 9_000)).0);
        assert!(!told(&chat(ChatStatus::Working, 9_000)).0);
        assert!(!told(&chat(ChatStatus::Starting, 9_000)).0, "starting another turn");
        assert!(!told(&chat(ChatStatus::Stopping(false), 9_000)).0);
        assert!(told(&chat(ChatStatus::Stopping(true), 9_000)).0);
    }
}
