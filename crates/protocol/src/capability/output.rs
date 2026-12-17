use serde::{Deserialize, Serialize};

use super::Claimed;
use super::area::area;
use crate::model::{MessageId, ModelName, ToolUseId, ids};

area! { "the agent's output";
    /// The agent's words stream as it writes them, and the event that records them holds exactly what streamed.
    StreamText => 1 stream_text: Claimed,
    /// The model's reasoning is recorded beside its words, in the form a chat chooses of those [`Thinking`] offers.
    Thinking => 2 thinking: Thinking,
    StreamThinking => 3 stream_thinking: Claimed,
    /// While the reasoning isn't shown, the agent reports how many tokens of it there are so far, each count replacing
    /// the last.
    ThinkingProgress => 4 thinking_progress: Claimed,
    /// The agent marks what it says along the way apart from its answer.
    Commentary => 5 commentary: Claimed,
    /// The todo list is reported whole each time it changes.
    Todos => 6 todos: Claimed,
    /// A turn's changes to files are reported file by file, as they stand after each change.
    TurnChanges => 7 turn_changes: Claimed,
    /// A reply from another model than the one chosen says so, with both models and why.
    Rerouting => 8 rerouting: Claimed,
    /// A request the agent retries by itself is reported as it waits.
    Retries => 9 retries: Claimed,
    /// Words the agent takes back after showing them are reported by message, and a client stops showing them.
    Retractions => 10 retractions: Claimed,
    /// After a turn, the agent suggests what the person might send next, which is kept until the next prompt.
    Suggestions => 11 suggestions: Claimed,
    /// The agent sums up a run of its calls in a line, which a client can show in place of the calls.
    CallSummaries => 12 call_summaries: Claimed,
    /// The agent can ask for the person's attention in its own words.
    Notifications => 13 notifications: Claimed,
    /// While the agent can't answer what was said out loud, the adapter says what it's doing, as [`CoverLine`] says.
    CoverLines => 14 cover_lines: Claimed,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Thinking {
    #[n(1)]
    pub default: ThinkingForm,
    #[serde(default)]
    #[n(2)]
    pub others: Vec<ThinkingForm>,
}

impl Thinking {
    /// Whether `form` is one of them. One this build doesn't know is none, since it would match another unknown one.
    pub fn offers(&self, form: ThinkingForm) -> bool {
        form != ThinkingForm::Unknown && (self.default == form || self.others.contains(&form))
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingForm {
    #[n(1)]
    Full,
    #[n(2)]
    Summary,
    #[n(3)]
    Highlights,
    /// None of it: the model still reasons, and only [`Capability::ThinkingProgress`] says how much.
    #[n(4)]
    Hidden,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TodoList {
    pub items: Vec<Todo>,
    /// Why the list is as it is, in the agent's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl TodoList {
    pub fn is_finished(&self) -> bool {
        !self.items.is_empty() && self.items.iter().all(|todo| todo.status.is_finished())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<TodoId>,
    pub text: String,
    pub status: TodoStatus,
    /// What it says while in progress, such as "Running the tests".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<Priority>,
    /// The items to be done first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<TodoId>,
}

ids!(
    /// The agent's own ID for a todo item.
    TodoId,
);

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Done,
    Cancelled,
    #[serde(other)]
    Unknown,
}

impl TodoStatus {
    pub const fn is_finished(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    Medium,
    Low,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Rerouted {
    pub from: ModelName,
    pub to: ModelName,
    /// How many distinct models had replied in this turn when the agent reported the change.
    #[serde(default, skip_serializing_if = "crate::skipped::is_zero")]
    pub after_models: u64,
    pub why: RerouteReason,
    pub lasts: RerouteLasts,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RerouteReason {
    Refused,
    Unavailable,
    /// The request was judged risky, and a safer model answered.
    Safety,
    /// The approval mode runs on another model.
    Mode,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RerouteLasts {
    Turn,
    Conversation,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Retrying {
    /// From 2.
    pub attempt: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub most: Option<u32>,
    /// From when the adapter reported it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_ms: Option<u64>,
    pub failure: crate::event::RequestFailure,
}

/// Its adapter numbers a run's waits from 1, one after another.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(transparent)]
pub struct CoverWait(pub u32);

/// Says only what the agent is doing, never an answer, an opinion or anything it hasn't done. Lines are numbered from 1
/// in their wait, so a device says each once, however often the tail is sent again. A later line takes the place of
/// the one before, and only [`super::Report::Covered`] or the agent's exit ends one otherwise.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CoverLine {
    pub wait: CoverWait,
    pub number: u32,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Retracted {
    pub messages: Vec<MessageId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CallSummary {
    pub calls: Vec<ToolUseId>,
    pub summary: String,
}
