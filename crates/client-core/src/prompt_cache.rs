use protocol::model::{PromptCache, Session, SessionStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversationCache<'a> {
    /// `None` where it holds none of the conversation, as after a compaction, or until the agent has said.
    pub held: Option<&'a PromptCache>,
    /// The context holds at least [`protocol::model::CACHE_WORTH_TELLING_TOKENS`].
    pub worth_telling: bool,
}

/// `None` while the agent works, which keeps the cache warm, or has a status this build doesn't know, which might
/// be working.
pub fn idle_cache<'a>(session: &Session, cache: ConversationCache<'a>) -> Option<&'a PromptCache> {
    let can_expire = match session.status {
        SessionStatus::Idle
        | SessionStatus::WaitingApproval
        | SessionStatus::Interrupted
        | SessionStatus::Background => true,
        SessionStatus::Running | SessionStatus::Unknown => false,
    };
    cache.held.filter(|_| can_expire)
}

pub fn cache_worth_telling<'a>(session: &Session, cache: ConversationCache<'a>) -> Option<&'a PromptCache> {
    idle_cache(session, cache).filter(|_| cache.worth_telling && session.is_open())
}

#[cfg(test)]
mod tests {
    use protocol::model::{
        CACHE_WORTH_TELLING_TOKENS, CacheTtl, ContextUsage, ConversationCache, Observation, Observed, PromptCache,
        Records, Rev, Seq, Session, SessionStatus,
    };
    use serde_json::json;

    use super::{cache_worth_telling, idle_cache};
    use crate::records::HubRecords;

    fn session(status: &str, used_tokens: u64) -> (Session, Observation) {
        let context = ContextUsage {
            used_tokens,
            max_tokens: 1_000_000,
            model_tokens: None,
            max_set_by: None,
            parts: Vec::new(),
        };
        let session = Session {
            status: serde_json::from_value::<SessionStatus>(json!(status)).unwrap(),
            last_seq: Seq::new(4),
            ..protocol::fixtures::session("s")
        };
        let held = PromptCache { used_at_ms: 0, ttl: CacheTtl::OneHour, model: None, tokens: 0 };
        let cache = Observed::AsOf { value: ConversationCache::worked_out(Some(held), Some(&context)), as_of_ms: 1 };
        (session.clone(), Observation::SessionCache { session_id: session.id, cache, rev: Rev::new(2) })
    }

    fn told((session, cache): &(Session, Observation)) -> (bool, bool) {
        let mut held = HubRecords::default();
        let listed = Records {
            sessions: vec![session.clone()],
            observations: vec![cache.clone()],
            rev: Rev::new(3),
            ..Records::default()
        };
        held.apply_list(listed);
        let snapshot = held.snapshot();
        let cache = snapshot.conversation_cache(snapshot.session(&session.id).unwrap());
        (idle_cache(session, cache).is_some(), cache_worth_telling(session, cache).is_some())
    }

    #[test]
    fn a_cache_is_worth_telling_of_once_the_context_is_big_enough_and_the_agent_isnt_working() {
        assert_eq!(told(&session("idle", CACHE_WORTH_TELLING_TOKENS)), (true, true));
        assert_eq!(told(&session("waiting_approval", 313_500)), (true, true), "it can expire while it waits");
        assert_eq!(told(&session("idle", CACHE_WORTH_TELLING_TOKENS - 1)), (true, false));
        assert_eq!(told(&session("running", 313_500)), (false, false), "each request keeps it warm");
        let (open, cache) = session("idle", 313_500);
        let closed = Session { closed_at_ms: Some(1), ..open };
        assert_eq!(told(&(closed, cache)), (true, false), "nobody will send a closed chat anything");
    }

    #[test]
    fn the_turns_card_says_what_the_cache_holds_whatever_the_size_but_not_while_the_agent_works() {
        assert!(told(&session("idle", 9_000)).0);
        assert!(!told(&session("running", 9_000)).0);
        assert!(!told(&session("thinking_hard", 9_000)).0, "a status from a newer hub might be working");
    }
}
