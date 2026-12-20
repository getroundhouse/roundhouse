use protocol::model::SubagentId;
use serde_json::Value;

use crate::codex::running::Shared;
use crate::codex::state::ThreadId;

#[derive(Default)]
pub(in crate::codex) struct Scope {
    /// The subagent it's from, or `None` for the agent's thread.
    pub(in crate::codex) parent: Option<SubagentId>,
    pub(in crate::codex) model: Option<String>,
}

/// `None` for a thread no known subagent runs in, which is never taken for the agent's thread.
pub(in crate::codex) fn scope(shared: &Shared, params: &Value) -> Option<Scope> {
    let Some(thread) = params["threadId"].as_str() else { return Some(Scope::default()) };
    let state = shared.state.lock();
    if state.thread.as_ref().is_none_or(|root| root.0 == thread) {
        return Some(Scope::default());
    }
    let subagent = ThreadId(thread.into()).subagent();
    let run = state.subagents.runs.get(&subagent)?;
    let model = run.details.model.as_ref().map(|model| model.as_str().to_owned());
    Some(Scope { parent: Some(subagent), model })
}
