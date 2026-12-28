/// Selects the prompts in the log of chat `?1` that its agent has only if a `prompt_taken` says so. Any other with no
/// outcome is from an older chat, whose agent got it where it's logged.
pub(in crate::store) const ONLY_IF_TAKEN: &str = "SELECT value FROM chats, json_each(chats.untaken) WHERE chats.id = ?1
    UNION ALL SELECT logged FROM scheduled_prompts WHERE session_id = ?1 AND logged IS NOT NULL";
