use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;

area! { "background work";
    /// Each subagent is reported as it starts, as its context grows and as it ends, its events are recorded as the
    /// subagent's, and its requests for approval come through the agent's, however the agent sends a subagent's work.
    Subagents => 1 subagents: Claimed,
    /// A prompt can go to a subagent of a named persona directly, without the agent choosing to.
    DirectSubagents => 2 direct_subagents: Claimed,
    /// Commands the agent leaves running carry on after its turn, listed until each ends or is stopped. A command that
    /// watches for something and wakes the agent each time is one, marked as a monitor.
    BackgroundCommands => 3 background_commands: BackgroundCommands,
    /// A tool call can carry on as a background task, and the agent hears how it ended.
    ToolTasks => 4 tool_tasks: Claimed,
    /// Any background task can be stopped, and the list says it was stopped rather than finishing.
    StopTasks => 5 stop_tasks: Claimed,
    /// What a background task has printed or done so far can be read while it runs, and once it's done.
    TaskOutput => 6 task_output: Claimed,
    /// The agent can set a prompt to send itself later, once or on a schedule, listed as a task until it's sent. The
    /// adapter ends its tasks with the process, so the hub doesn't start the agent for one.
    Schedules => 7 schedules: Claimed,
    /// The agent can run a script that runs its own subagents, as a background task listed until it ends.
    Workflows => 8 workflows: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackgroundCommands {
    #[n(1)]
    pub hears: Hears,
}

/// A client says it beside the command.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Hears {
    /// In a new turn, which it starts by itself.
    #[n(1)]
    AtOnce,
    /// Only when it next looks, in a turn something else started.
    #[n(2)]
    WhenItLooks,
    #[serde(other)]
    #[n(3)]
    Unknown,
}
