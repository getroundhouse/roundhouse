use std::collections::{HashMap, HashSet};

use protocol::event::{EventBody, TaskOutcome};
use protocol::model::{SubagentId, TaskId, ToolUseId};
use serde_json::Value;

use super::super::tasks::outcome;
use super::super::{id_of, str_of, string_of};

/// Each subagent is named by the task it runs as, which its lines name as `agent_id`. Not by its call, since the CLI
/// starts the task again under a new call when the agent carries on with it, and a task's end doesn't always name it.
#[derive(Debug, Default)]
pub(in super::super) struct Subagents {
    pub(super) by_task: HashMap<TaskId, SubagentId>,
    /// For a line that names only its parent, as a streamed message may.
    pub(super) by_call: HashMap<ToolUseId, SubagentId>,
    pub(super) in_background: HashSet<SubagentId>,
}

impl Subagents {
    pub(in super::super) fn in_background(&self, subagent: &SubagentId) -> bool {
        self.in_background.contains(subagent)
    }

    pub(in super::super) fn at_work(&self, subagent: &SubagentId) -> bool {
        self.by_task.values().any(|working| working == subagent)
    }

    /// `None` for the agent's own request.
    pub(in super::super) fn asked_by(value: &Value) -> Option<SubagentId> {
        id_of(value.get("request")?, "agent_id")
    }

    /// `None` for the agent's own line. A subagent whose start wasn't heard, such as before the adapter started again,
    /// is named by its call.
    pub(in super::super) fn of_line(&self, value: &Value) -> Option<SubagentId> {
        let call: ToolUseId = id_of(value, "parent_tool_use_id")?;
        let named = id_of(value, "agent_id").or_else(|| self.by_call.get(&call).cloned());
        Some(named.unwrap_or_else(|| SubagentId::of_call(&call)))
    }

    pub(in super::super) fn read(&mut self, value: &Value) -> Option<EventBody> {
        if str_of(value, "type") != Some("system") {
            return None;
        }
        match str_of(value, "subtype")? {
            // Other tasks, such as a command left running, have another `task_type`.
            "task_started" if str_of(value, "task_type") == Some("local_agent") => {
                let call: ToolUseId = id_of(value, "tool_use_id")?;
                let task: Option<TaskId> = id_of(value, "task_id");
                let subagent = task.as_ref().map_or_else(|| SubagentId::of_call(&call), |task| task.as_str().into());
                if let Some(task) = task {
                    self.by_task.insert(task, subagent.clone());
                }
                self.by_call.insert(call.clone(), subagent.clone());
                let in_background = value.get("is_backgrounded").and_then(Value::as_bool) == Some(true);
                if in_background {
                    self.in_background.insert(subagent.clone());
                }
                Some(EventBody::SubagentStarted {
                    call,
                    subagent: Some(subagent),
                    kind: string_of(value, "subagent_type"),
                    description: string_of(value, "description"),
                    prompt: string_of(value, "prompt"),
                    in_background,
                })
            }
            // Only a subagent's task is in `by_task`, so another task's progress, such as a tool's, stays as it was,
            // and so does a line with no count.
            "task_progress" => {
                let subagent = self.by_task.get(&id_of::<TaskId>(value, "task_id")?)?.clone();
                Some(EventBody::SubagentContext { subagent, tokens: context_tokens(value)? })
            }
            "task_notification" => {
                let subagent = self.by_task.remove(&id_of::<TaskId>(value, "task_id")?)?;
                self.in_background.remove(&subagent);
                let outcome = outcome(value);
                // Stopped, it only says so.
                let report = string_of(value, "summary").filter(|_| outcome == TaskOutcome::Finished);
                Some(EventBody::SubagentEnded { subagent, outcome, report, context_tokens: context_tokens(value) })
            }
            _ => None,
        }
    }
}

fn context_tokens(value: &Value) -> Option<u64> {
    value.get("usage")?.get("total_tokens")?.as_u64()
}
