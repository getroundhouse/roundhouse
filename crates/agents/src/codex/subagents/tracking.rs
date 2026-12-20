use std::collections::HashMap;

use protocol::capability::calls::call::StartSubagent;
use protocol::event::{AgentTask, TaskKind};
use protocol::model::{SubagentId, ToolUseId};

use crate::codex::state::{ThreadId, TurnId};

/// One subagent per thread, however many turns it takes, since a follow-up carries on in the same thread.
#[derive(Default)]
pub(in crate::codex) struct Subagents {
    pub(in crate::codex) runs: HashMap<SubagentId, Run>,
}

impl Subagents {
    pub(in crate::codex) fn at_work(&self, subagent: &SubagentId) -> bool {
        self.runs.get(subagent).is_some_and(|run| !run.ended)
    }

    pub(in crate::codex) fn tasks(&self) -> impl Iterator<Item = AgentTask> {
        self.runs.iter().filter(|(_, run)| !run.ended).map(|(subagent, run)| AgentTask {
            description: run.details.description.clone(),
            call: Some(run.call.clone()),
            subagent: Some(subagent.clone()),
            part_of: run.parent.clone().filter(|parent| self.at_work(parent)),
            ..AgentTask::new(run.call.to_string(), TaskKind::Subagent)
        })
    }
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
    pub(in crate::codex) turn: Option<TurnId>,
    pub(in crate::codex) reply: Option<String>,
    pub(in crate::codex) ended: bool,
    pub(super) answered: bool,
}
