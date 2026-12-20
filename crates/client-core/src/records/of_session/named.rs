use std::sync::Arc;

use protocol::model::{Subagent, SubagentId};

/// A subagent tab opened before its subagent's record came names it by the call that started it.
pub fn subagent_named<'a>(subagents: &'a [Arc<Subagent>], named: &SubagentId) -> Option<&'a Arc<Subagent>> {
    let by_id = subagents.iter().find(|subagent| subagent.id == *named);
    by_id.or_else(|| subagents.iter().find(|subagent| SubagentId::of_call(&subagent.call) == *named))
}
