use serde::{Deserialize, Serialize};

use super::{EventBody, TaskOutcome};
use crate::capability::setup::ServerName;
use crate::model::{EndedWait, SubagentId, TaskId, ToolUseId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AgentTask {
    pub id: TaskId,
    /// In the agent's own words. In an older list it can be the whole command.
    #[serde(default)]
    pub description: Option<String>,
    /// Where the agent didn't say what the task is for. `None` where it said, and where the command isn't known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub kind: TaskKind,
    /// The call that started it, or started it again. `None` from an agent that doesn't say, and in an older list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ToolUseId>,
    /// `None` for any other kind, from an agent that doesn't say, and in an older list, whose `call` names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<SubagentId>,
    /// `None` for the agent's tasks, for one whose subagent has ended, and from an agent that doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of: Option<SubagentId>,
    /// `None` for any other task, from an agent that doesn't say, and in an older list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<TaskTool>,
}

impl AgentTask {
    pub fn new(id: impl Into<TaskId>, kind: TaskKind) -> Self {
        Self {
            id: id.into(),
            description: None,
            command: None,
            kind,
            call: None,
            subagent: None,
            part_of: None,
            tool: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TaskTool {
    pub server: ServerName,
    pub tool: String,
}

#[rrpc::message(open = Self::Command)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[n(1)]
    Subagent,
    /// A command that watches for something, and wakes the agent each time it happens. It does nothing meanwhile.
    #[n(2)]
    Monitor,
    /// Kept by the hub, so it goes on across the hub's restart.
    #[n(3)]
    Wait,
    /// It might end by itself, as a test run does, or be held open, as an app is, and the agent doesn't say which. A
    /// kind this build doesn't know reads as this, since it claims least.
    #[serde(other)]
    #[n(4)]
    Command,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct EndedTask {
    pub task: AgentTask,
    pub outcome: TaskOutcome,
    /// Added by the hub, since the agent hears only the tool's answer. `None` for any other kind, and for a wait the
    /// hub has no record of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<EndedWait>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskChange {
    Started,
    Progressed,
    Updated,
    Ended,
    #[serde(other)]
    Unknown,
}

impl EventBody {
    /// `None` leaves what was running as it was. The list empties as the agent starts or exits.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only `AgentTasks`, `AgentStarted` and `AgentExited` change what runs in the background"
    )]
    pub fn sets_background(&self) -> Option<&[AgentTask]> {
        match self {
            EventBody::AgentTasks { tasks, .. } => Some(tasks),
            EventBody::AgentStarted { .. } | EventBody::AgentExited { .. } => Some(&[]),
            _ => None,
        }
    }
}
