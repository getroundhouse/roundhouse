use std::collections::{BTreeMap, BTreeSet};

use protocol::event::{AgentTask, EventBody, TaskChange, TaskKind, TaskOutcome, TaskTool};
use protocol::model::{SubagentId, TaskId, ToolUseId};
use protocol::worker::{TOOLS_SERVER, WAIT_TOOL, WAITS_TOOL};
use serde_json::Value;

use super::super::super::tool_servers::Servers;
use super::super::calls::OpenCalls;
use super::super::subagents::Subagents;
use super::super::{Parsed, id_of, other, str_of, string_of};

const MONITOR: &str = "Monitor";
const SUBAGENT: &str = "local_agent";
const MCP_TASK: &str = "mcp_task";

/// `background_tasks_changed`, which lists every task each time.
pub(in super::super) fn listed(value: &Value, servers: &Servers) -> Parsed {
    match value.get("tasks").and_then(Value::as_array) {
        Some(tasks) => {
            let tasks = tasks.iter().filter_map(|value| task(value, servers)).collect();
            Parsed::Event(EventBody::AgentTasks { tasks, stopped: Vec::new() })
        }
        // Saying nothing is running when it can't tell would let the agent be stopped mid-task.
        None => other("system/background_tasks_changed"),
    }
}

fn task(value: &Value, servers: &Servers) -> Option<AgentTask> {
    let task_type = str_of(value, "task_type");
    let described = str_of(value, "description").filter(|_| task_type == Some(MCP_TASK));
    let tool = described.and_then(|description| servers.tool_of(description));
    let kind = match task_type {
        Some(SUBAGENT) => TaskKind::Subagent,
        Some(MCP_TASK) if tool.as_ref().is_some_and(is_a_wait) => TaskKind::Wait,
        // A monitor's task type is `local_bash` too, as a command's is.
        _ => TaskKind::Command,
    };
    let id: TaskId = id_of(value, "task_id")?;
    let subagent = (kind == TaskKind::Subagent).then(|| id.as_str().into());
    Some(AgentTask { description: string_of(value, "description"), subagent, tool, ..AgentTask::new(id, kind) })
}

/// Read from the list rather than the call, since a CLI started again with `--resume` lists the task before any
/// prompt, and the call was another process's.
fn is_a_wait(tool: &TaskTool) -> bool {
    tool.server.as_str() == TOOLS_SERVER && matches!(tool.tool.as_str(), WAIT_TOOL | WAITS_TOOL)
}

#[derive(Debug, Default)]
pub(in super::super) struct Tasks {
    /// Those the CLI said it stopped, until a list leaves them out. It says so before the list.
    pub(super) stopped: BTreeSet<TaskId>,
    /// Kept past a task's `task_notification` until a list leaves it out, since the CLI can list a task once more
    /// after saying it ended.
    pub(super) started: BTreeMap<TaskId, Started>,
    pub(super) newest: Vec<AgentTask>,
    /// Lines about these are dropped, since a task in the foreground has its call and result say everything of it.
    pub(super) foreground: BTreeSet<TaskId>,
}

#[derive(Debug)]
pub(super) struct Started {
    call: ToolUseId,
    monitor: bool,
    /// The subagent whose call it is. The CLI tells that subagent how the task ends, and seldom the agent.
    by: Option<SubagentId>,
    /// The command it runs, if its caller didn't say what it's for, which the CLI then describes it as.
    command: Option<String>,
}

impl Tasks {
    /// The CLI lists a task that starts in the background a line before `task_started` names its call. So this
    /// returns the newest list to say again where the call changes what's shown, and as a subagent with tasks starts
    /// or ends. `task_started` comes before its call's result, so the call is still among `calls`.
    pub(in super::super) fn note(&mut self, value: &Value, calls: &OpenCalls) -> Option<EventBody> {
        match (str_of(value, "type"), str_of(value, "subtype")) {
            (Some("system"), Some("task_started")) => return self.note_started(value, calls),
            (Some("system"), Some("task_notification")) => {
                let id = id_of::<TaskId>(value, "task_id")?;
                let part_of_it = |task: &AgentTask| task.part_of.as_ref().is_some_and(|of| of.as_str() == id.as_str());
                let again = self.newest.iter().any(part_of_it).then(|| self.again());
                if !self.lists(&id) {
                    self.started.remove(&id);
                }
                if str_of(value, "status") == Some("stopped") {
                    self.stopped.insert(id);
                }
                return again;
            }
            _ => {}
        }
        None
    }

    fn again(&self) -> EventBody {
        EventBody::AgentTasks { tasks: self.newest.clone(), stopped: Vec::new() }
    }

    fn lists(&self, id: &TaskId) -> bool {
        self.newest.iter().any(|task| task.id == *id)
    }

    fn has_tasks(&self, id: &TaskId) -> bool {
        let of_it = |started: &Started| started.by.as_ref().is_some_and(|by| by.as_str() == id.as_str());
        self.newest.iter().any(|task| self.started.get(&task.id).is_some_and(of_it))
    }

    pub(super) fn note_started(&mut self, value: &Value, calls: &OpenCalls) -> Option<EventBody> {
        let call: ToolUseId = id_of(value, "tool_use_id")?;
        let id: TaskId = id_of(value, "task_id")?;
        let known = self.started.remove(&id);
        let started = match (calls.tool(&call), known) {
            // Started again under a call that's been answered, which says nothing more.
            (None, Some(known)) => Started { call, ..known },
            (tool, _) => Started {
                monitor: tool == Some(MONITOR),
                by: calls.by(&call).cloned(),
                command: calls.undescribed_command(&call).map(str::to_string),
                call,
            },
        };
        let is_subagent = str_of(value, "task_type") == Some(SUBAGENT);
        let shown = is_subagent || started.monitor || started.by.is_some() || started.command.is_some();
        let again = (shown && self.lists(&id)) || self.has_tasks(&id);
        self.started.insert(id, started);
        again.then(|| self.again())
    }

    /// Called on every line, a subagent's too, so no task is left noted after it ends.
    pub(in super::super) fn in_foreground(&mut self, value: &Value) -> bool {
        if str_of(value, "type") != Some("system") {
            return false;
        }
        let Some(id) = id_of::<TaskId>(value, "task_id") else { return false };
        match str_of(value, "subtype") {
            // A task started again, as a subagent can be, is where its new start says.
            Some("task_started") => {
                let in_foreground = value.get("is_backgrounded").and_then(Value::as_bool) == Some(false);
                if in_foreground {
                    self.foreground.insert(id);
                } else {
                    self.foreground.remove(&id);
                }
                in_foreground
            }
            Some("task_updated") if value.pointer("/patch/is_backgrounded").and_then(Value::as_bool) == Some(true) => {
                self.foreground.remove(&id);
                false
            }
            Some("task_progress" | "task_updated") => self.foreground.contains(&id),
            Some("task_notification") => self.foreground.remove(&id),
            _ => false,
        }
    }

    pub(in super::super) fn task(&self, id: &TaskId) -> Option<&AgentTask> {
        self.newest.iter().find(|task| task.id == *id)
    }

    /// Whether a subagent's call started the task `id`, so the agent seldom hears how it ends.
    pub(in super::super) fn a_subagents(&self, id: &TaskId) -> bool {
        self.started.get(id).is_some_and(|started| started.by.is_some())
    }

    /// Returns the tasks the CLI said it stopped that the list leaves out, and forgets them.
    pub(in super::super) fn listed(&mut self, tasks: &mut [AgentTask], subagents: &Subagents) -> Vec<TaskId> {
        let left = |id: &TaskId| self.newest.iter().any(|t| t.id == *id) && tasks.iter().all(|t| t.id != *id);
        self.started.retain(|id, _| !left(id));
        for task in tasks.iter_mut() {
            let Some(started) = self.started.get(&task.id) else { continue };
            if started.monitor {
                task.kind = TaskKind::Monitor;
            }
            task.call = Some(started.call.clone());
            task.part_of = started.by.clone().filter(|by| subagents.at_work(by));
            if let Some(command) = &started.command {
                (task.description, task.command) = (None, Some(command.clone()));
            }
        }
        self.newest = tasks.to_vec();
        let (gone, still_listed): (BTreeSet<_>, _) =
            std::mem::take(&mut self.stopped).into_iter().partition(|id| tasks.iter().all(|t| t.id != *id));
        self.stopped = still_listed;
        gone.into_iter().collect()
    }
}

pub(in super::super) fn changed(value: &Value, in_foreground: bool) -> Option<Parsed> {
    if str_of(value, "type") != Some("system") {
        return None;
    }
    let change = match str_of(value, "subtype")? {
        "task_started" => TaskChange::Started,
        "task_progress" => TaskChange::Progressed,
        "task_updated" => TaskChange::Updated,
        "task_notification" => TaskChange::Ended,
        _ => return None,
    };
    let task = id_of::<TaskId>(value, "task_id")?;
    if in_foreground {
        return Some(Parsed::Drop);
    }
    let call = str_of(value, "tool_use_id").filter(|id| !id.is_empty()).map(ToolUseId::from);
    let outcome = (change == TaskChange::Ended && str_of(value, "status").is_some()).then(|| outcome(value));
    Some(Parsed::Event(EventBody::TaskChanged { task, change, call, outcome }))
}

pub(in super::super) fn outcome(value: &Value) -> TaskOutcome {
    match str_of(value, "status") {
        Some("completed") => TaskOutcome::Finished,
        Some("failed") => TaskOutcome::Failed,
        Some("stopped") => TaskOutcome::Stopped,
        _ => TaskOutcome::Unknown,
    }
}
