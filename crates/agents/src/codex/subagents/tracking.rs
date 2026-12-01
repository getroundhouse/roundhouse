use std::collections::HashMap;

use protocol::capability::calls::call::StartSubagent;
use protocol::model::{SubagentId, ToolUseId};

use crate::codex::state::{ThreadId, TurnId};

/// One subagent per thread, however many turns it takes, since a follow-up carries on in the same thread.
#[derive(Default)]
pub(in crate::codex) struct Subagents {
    pub(in crate::codex) runs: HashMap<SubagentId, Run>,
}

impl ThreadId {
    pub(in crate::codex) fn subagent(&self) -> SubagentId {
        self.0.as_str().into()
    }
}

pub(in crate::codex) struct Run {
    pub(super) call: ToolUseId,
    pub(super) parent: Option<SubagentId>,
    pub(super) details: StartSubagent,
    /// Only this turn's end ends it, so one that ends late, once a follow-up has started, doesn't.
    pub(super) turn: Option<TurnId>,
    pub(in crate::codex) reply: Option<String>,
    pub(in crate::codex) ended: bool,
    pub(super) answered: bool,
}
