//! The CLI's next request to the model, which `status` `requesting` says, takes in each task that ended before it. A
//! task that ends after a turn's last request starts a turn of its own, with `init` and no prompt.

use protocol::capability::turns::OwnTurn;
use protocol::event::{AgentTask, EndedTask, EventBody};
use serde_json::Value;

use super::super::tasks::{Tasks, outcome};
use super::super::{id_of, str_of};

#[derive(Debug, Default)]
pub(in super::super) struct OwnTurns {
    held: Vec<EndedTask>,
    prompted: bool,
}

impl OwnTurns {
    /// Returns why, for the `init` of a turn the agent starts by itself.
    pub(in super::super) fn note(&mut self, value: &Value, tasks: &Tasks) -> Option<EventBody> {
        match (str_of(value, "type"), str_of(value, "subtype")) {
            (Some("system"), Some("task_notification")) => self.held.extend(ended(value, tasks)),
            (Some("system"), Some("status")) if str_of(value, "status") == Some("requesting") => self.held.clear(),
            // A prompt the CLI starts on starts the next turn, whatever else it takes in, and so does a message from
            // another session. One taken mid-turn goes with that turn, which its end says.
            (Some("command_lifecycle"), _) if str_of(value, "state") == Some("started") => self.prompted = true,
            (Some("result"), _) => self.prompted = false,
            (Some("system"), Some("init")) => {
                let ended = std::mem::take(&mut self.held);
                let prompted = std::mem::take(&mut self.prompted);
                return (!prompted && !ended.is_empty()).then_some(EventBody::OwnTurn(OwnTurn::TaskEnded { ended }));
            }
            _ => {}
        }
        None
    }
}

/// `None` for a task that isn't the agent's to hear of: one no list held, which ran in the foreground, and one a
/// subagent's call started.
fn ended(value: &Value, tasks: &Tasks) -> Option<EndedTask> {
    let id = id_of(value, "task_id")?;
    if tasks.a_subagents(&id) {
        return None;
    }
    let listed = tasks.task(&id)?;
    let call = id_of(value, "tool_use_id").or_else(|| listed.call.clone());
    Some(EndedTask { task: AgentTask { call, ..listed.clone() }, outcome: outcome(value), wait: None })
}
