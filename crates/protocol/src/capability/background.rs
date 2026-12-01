use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;

area! { "background work";
    /// Each subagent is reported as it starts, as its context grows and as it ends, its events are recorded as its own,
    /// and its requests for approval come through the agent's, however the agent sends a subagent's work.
    Subagents => subagents: Claimed,
    /// A prompt can go to a subagent of a named persona directly, without the agent choosing to.
    DirectSubagents => direct_subagents: Claimed,
    /// Commands the agent leaves running carry on after its turn, listed until each ends or is stopped. A command that
    /// watches for something and wakes the agent each time is one, marked as a monitor.
    BackgroundCommands => background_commands: BackgroundCommands,
    /// A tool call can carry on in the background as a task of its own, and the agent hears how it ended.
    ToolTasks => tool_tasks: Claimed,
    /// Any background task can be stopped, and the list says it was stopped rather than finishing.
    StopTasks => stop_tasks: Claimed,
    /// What a background task has printed or done so far can be read while it runs, and once it's done.
    TaskOutput => task_output: Claimed,
    /// The agent can set a prompt to send itself later, once or on a schedule, listed as a task until it's sent. The
    /// adapter ends its tasks with the process, so the hub doesn't start the agent for one.
    Schedules => schedules: Claimed,
    /// The agent can run a script that runs subagents of its own, as a background task listed until it ends.
    Workflows => workflows: Claimed,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundCommands {
    pub hears: Hears,
}

/// A client says it beside the command.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Hears {
    /// In a turn of its own, which it starts by itself.
    AtOnce,
    /// Only when it next looks, in a turn something else started.
    WhenItLooks,
    #[serde(other)]
    Unknown,
}
