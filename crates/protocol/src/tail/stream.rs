use serde::{Deserialize, Serialize};

use crate::capability::output::ThinkingForm;
use crate::event::EventBody;
use crate::model::{MessageId, RunId, Seq, SpokenThrough, SubagentId};

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    #[n(1)]
    Text,
    #[n(2)]
    Thinking,
    #[n(3)]
    ToolUse,
    #[serde(other)]
    #[n(4)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StreamDelta {
    /// The hub sets it, and passes on only the current run's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    #[n(2)]
    pub message_id: MessageId,
    /// `None` for the agent itself.
    #[serde(default, rename = "parent_tool_use_id")]
    #[n(3)]
    pub subagent: Option<SubagentId>,
    #[n(4)]
    pub change: DeltaChange,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeltaChange {
    #[n(1)]
    BlockStart {
        #[n(1)]
        index: u32,
        #[n(2)]
        kind: BlockKind,
        #[n(3)]
        tool_name: Option<String>,
    },
    #[n(2)]
    Text {
        #[n(1)]
        index: u32,
        #[n(2)]
        text: String,
    },
    #[n(3)]
    Thinking {
        #[n(1)]
        index: u32,
        #[n(2)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[n(3)]
        form: Option<ThinkingForm>,
    },
    #[n(4)]
    ToolInput {
        #[n(1)]
        index: u32,
        #[n(2)]
        json: String,
    },
    #[n(5)]
    MessageStop,
    #[serde(other)]
    #[n(6)]
    Unknown,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Tail {
    #[n(1)]
    pub messages: Vec<TailMessage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(2)]
    pub in_background: Vec<InBackground>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub compacting: Option<Compacting>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub retrying: Option<Retrying>,
    /// Boxed, since only conversation mode has one, and a client's subscription moves every tail by value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub covering: Option<Box<super::Covering>>,
    /// How far the device with the chat's conversation has read the agent's reply out loud. It's in no run, so it
    /// outlasts the turn and the agent. Only the hub sets it, and never in a subagent's tail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(6)]
    pub speaking: Option<SpokenThrough>,
}

/// A compaction under way, or asked for.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Compacting {
    /// `None` for one only asked for so far.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    /// Where the request for it is recorded, until the agent says it has begun, so dropping the request ends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub asked: Option<Seq>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub written_chars: Option<u64>,
}

/// The agent trying a request again. It's over once the agent writes again, the request fails for good, or the turn or
/// the agent ends.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retrying {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    /// The try that comes next, from 1.
    #[n(2)]
    pub attempt: u32,
    /// How many tries it makes before it gives up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub of: Option<u32>,
    /// The HTTP status the last try failed with, when it got one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(4)]
    pub status: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub delay_ms: Option<u64>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct InBackground {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    #[serde(rename = "call")]
    #[n(2)]
    pub subagent: SubagentId,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TailMessage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(1)]
    pub run: Option<RunId>,
    #[n(2)]
    pub message_id: MessageId,
    /// `None` for the agent itself.
    #[serde(rename = "parent_tool_use_id")]
    #[n(3)]
    pub subagent: Option<SubagentId>,
    #[n(4)]
    pub blocks: Vec<TailBlock>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct TailBlock {
    #[n(1)]
    pub index: u32,
    #[n(2)]
    pub kind: BlockKind,
    #[n(3)]
    pub tool_name: Option<String>,
    /// Text, thinking text, or the partial JSON of a tool's input.
    #[n(4)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub thinking_form: Option<ThinkingForm>,
}

impl Tail {
    pub fn apply(&mut self, delta: &StreamDelta) {
        if delta.subagent.is_none() {
            self.retried(delta.run);
        }
        if matches!(delta.change, DeltaChange::MessageStop) {
            self.messages.retain(|m| m.message_id != delta.message_id);
            return;
        }
        let position = self.messages.iter().position(|m| m.message_id == delta.message_id).unwrap_or_else(|| {
            self.messages.push(TailMessage {
                run: delta.run,
                message_id: delta.message_id.clone(),
                subagent: delta.subagent.clone(),
                blocks: Vec::new(),
            });
            self.messages.len() - 1
        });
        let message = &mut self.messages[position];
        match &delta.change {
            DeltaChange::BlockStart { index, kind, tool_name } => {
                let block = block_mut(message, *index, *kind);
                block.kind = *kind;
                block.tool_name.clone_from(tool_name);
            }
            DeltaChange::Text { index, text } => block_mut(message, *index, BlockKind::Text).text.push_str(text),
            DeltaChange::Thinking { index, text, form } => {
                let block = block_mut(message, *index, BlockKind::Thinking);
                block.thinking_form = *form;
                block.text.push_str(text);
            }
            DeltaChange::ToolInput { index, json } => {
                block_mut(message, *index, BlockKind::ToolUse).text.push_str(json);
            }
            DeltaChange::MessageStop | DeltaChange::Unknown => {}
        }
    }

    /// Claude sends a finished block as an `Assistant` event before starting the next, so that event closes its
    /// message. An end clears only what its run or an earlier one is writing, since a replaced agent's last events can
    /// arrive after its replacement has started. A compaction starts when it's asked for, so the wait for an agent to
    /// start isn't a bare wait, and the agent writing again ends it, since it can't write while compacting.
    pub fn on_event(&mut self, seq: Seq, run: Option<RunId>, body: &EventBody) {
        self.heard(Some(seq), run, body);
    }

    /// `seq` is `None` for an event no hub has recorded yet.
    pub(super) fn heard(&mut self, seq: Option<Seq>, run: Option<RunId>, body: &EventBody) {
        match body {
            EventBody::Assistant { message_id, subagent, .. } => {
                self.assistant(run, message_id.as_ref(), subagent.as_ref());
            }
            EventBody::RequestFailed { subagent: None, .. } => self.retried(run),
            EventBody::TurnEnded { .. } => self.turn_ended(run),
            EventBody::AgentExited { .. } => self.agent_exited(run),
            EventBody::SubagentStarted { in_background: true, .. } => {
                if let Some(subagent) = body.subagent_started() {
                    self.in_background(run, subagent);
                }
            }
            EventBody::SubagentEnded { subagent, .. } => self.subagent_ended(subagent),
            EventBody::CompactionAsked { .. } => {
                self.compacting = Some(Compacting { run, asked: seq, written_chars: None });
            }
            EventBody::AgentCompacting { written_chars } => {
                self.compacting = Some(Compacting { run, asked: None, written_chars: *written_chars });
            }
            EventBody::AgentCompacted { .. } => self.compacted(run),
            EventBody::PromptDropped { prompt } => {
                self.compacting = self.compacting.take().filter(|compacting| compacting.asked != Some(*prompt));
            }
            EventBody::UserPrompt { .. }
            | EventBody::PromptTaken { .. }
            | EventBody::PromptUnconfirmed { .. }
            | EventBody::AgentStarted { .. }
            | EventBody::AgentInit { .. }
            | EventBody::AgentState { .. }
            | EventBody::AgentTasks { .. }
            | EventBody::OwnTurn(_)
            | EventBody::AgentLimits { .. }
            | EventBody::AgentUser { .. }
            | EventBody::ToolCallDropped { .. }
            | EventBody::CommandAsked { .. }
            | EventBody::CommandStarted { .. }
            | EventBody::CommandEnded { .. }
            | EventBody::ApprovalRequested { .. }
            | EventBody::ApprovalResolved { .. }
            | EventBody::Notice { .. }
            | EventBody::RequestFailed { subagent: Some(_), .. }
            | EventBody::AgentMode { .. }
            | EventBody::SubagentStarted { in_background: false, .. }
            | EventBody::SubagentContext { .. }
            | EventBody::TaskChanged { .. }
            | EventBody::AgentOther { .. }
            | EventBody::QuestionAsked { .. }
            | EventBody::QuestionWithdrawn { .. }
            | EventBody::GoalBlocked { .. }
            | EventBody::GoalResolved { .. }
            | EventBody::GoalMet(_)
            | EventBody::ModelRerouted(_)
            | EventBody::CacheExpired { .. }
            | EventBody::AgentChanged { .. }
            | EventBody::ConversationStarted { .. }
            | EventBody::ChatTitleChecked(_)
            | EventBody::WorkspaceTitleChecked(_)
            | EventBody::Diagnostic { .. }
            | EventBody::Unknown => {}
        }
    }

    fn assistant(&mut self, run: Option<RunId>, id: Option<&MessageId>, subagent: Option<&SubagentId>) {
        if let Some(id) = id {
            self.messages.retain(|m| m.message_id != *id);
        }
        if subagent.is_none() {
            self.compacted(run);
            self.retried(run);
        }
    }

    pub fn turn_ended(&mut self, run: Option<RunId>) {
        let in_background = &self.in_background;
        let carries_on = |subagent: &SubagentId| in_background.iter().any(|b| b.subagent == *subagent);
        self.messages.retain(|m| later(run, m.run) || m.subagent.as_ref().is_some_and(carries_on));
        self.compacted(run);
        self.retried(run);
    }

    pub fn agent_exited(&mut self, run: Option<RunId>) {
        self.messages.retain(|m| later(run, m.run));
        self.in_background.retain(|b| later(run, b.run));
        self.compacted(run);
        self.retried(run);
        self.uncovered(run);
    }

    fn in_background(&mut self, run: Option<RunId>, subagent: SubagentId) {
        if !self.in_background.iter().any(|b| b.subagent == subagent) {
            self.in_background.push(InBackground { run, subagent });
        }
    }

    fn subagent_ended(&mut self, subagent: &SubagentId) {
        self.messages.retain(|m| m.subagent.as_ref() != Some(subagent));
        self.in_background.retain(|b| b.subagent != *subagent);
    }

    pub(super) fn compacted(&mut self, run: Option<RunId>) {
        self.compacting = self.compacting.take().filter(|compacting| later(run, compacting.run));
    }

    pub fn retrying(&mut self, run: RunId, retrying: Retrying) {
        self.retrying = Some(Retrying { run: Some(run), ..retrying });
    }

    fn retried(&mut self, run: Option<RunId>) {
        self.retrying = self.retrying.take().filter(|retrying| later(run, retrying.run));
    }

    /// Whether nothing is being written. A reply being read out is written already.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty() && self.compacting.is_none() && self.retrying.is_none()
    }

    /// Unlike [`Tail::is_empty`], a subagent in the background counts, though it writes nothing until it does.
    pub fn holds_nothing(&self) -> bool {
        // How far a reply has been read out is in no run.
        let Tail { messages, in_background, compacting, retrying, covering, speaking: _ } = self;
        let unsaid = compacting.is_none() && retrying.is_none() && covering.is_none();
        messages.is_empty() && in_background.is_empty() && unsaid
    }

    /// Takes in an event a worker sends on before the hub records it. Only a compaction being asked for needs its seq,
    /// and the hub records that itself.
    pub fn on_agent_event(&mut self, run: RunId, body: &EventBody) {
        self.heard(None, Some(run), body);
    }
}

/// Whether what `by` writes comes from a run after `ended`. Nothing comes after an event with no run, which the hub
/// recorded.
pub(super) fn later(ended: Option<RunId>, by: Option<RunId>) -> bool {
    ended.is_some_and(|ended| by.is_some_and(|by| by > ended))
}

fn block_mut(message: &mut TailMessage, index: u32, kind: BlockKind) -> &mut TailBlock {
    let position = message.blocks.iter().position(|b| b.index == index).unwrap_or_else(|| {
        message.blocks.push(TailBlock { thinking_form: None, index, kind, tool_name: None, text: String::new() });
        message.blocks.len() - 1
    });
    &mut message.blocks[position]
}
