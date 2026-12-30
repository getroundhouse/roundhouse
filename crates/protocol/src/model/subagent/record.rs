use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::event::{Denied, TaskOutcome};
use crate::model::{ChatId, ModelName, Rev, Seq, SubagentId, ToolUseId};

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Subagent {
    #[n(1)]
    #[serde(rename = "session_id")]
    pub chat_id: ChatId,
    #[n(2)]
    pub id: SubagentId,
    #[n(3)]
    pub call: ToolUseId,
    #[serde(default)]
    #[n(4)]
    pub kind: Option<String>,
    #[serde(default)]
    #[n(5)]
    pub description: Option<String>,
    #[serde(default)]
    #[n(6)]
    pub prompt: Option<String>,
    #[serde(default)]
    #[n(7)]
    pub in_background: bool,
    /// As its newest reply named it. `None` until it's replied, and for one that replied before this was kept.
    #[serde(default)]
    #[n(8)]
    pub model: Option<ModelName>,
    #[n(9)]
    pub status: SubagentStatus,
    /// When it started, or started again once it had ended, so how long it's been at it, or took, is from then.
    #[n(10)]
    pub started_at_ms: i64,
    #[serde(default)]
    #[n(11)]
    pub ended_at_ms: Option<i64>,
    /// As its agent last counted them, not what its requests took in all, so it can fall, as when the subagent
    /// compacts. `None` until the agent says, from an agent that can't say, and for one that ended before this was
    /// kept.
    #[serde(default)]
    #[n(12)]
    pub context_tokens: Option<u64>,
    #[serde(default)]
    #[n(13)]
    pub calls: u32,
    /// Emptied when it ends. `None` until it's done something, and where the hub can't read what it stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(14)]
    pub lately: Option<Lately>,
    #[serde(default)]
    #[n(15)]
    pub report: Option<String>,
    #[n(16)]
    pub rev: Rev,
    /// The events that say only what the report says again. Emptied when it starts again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(17)]
    #[cbor(default)]
    pub report_repeats: Vec<Seq>,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubagentStatus {
    #[n(1)]
    Working,
    #[n(2)]
    Finished,
    #[n(3)]
    Failed,
    /// The agent stopped it, or it went with the agent.
    #[n(4)]
    Stopped,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

impl SubagentStatus {
    pub fn ended(outcome: TaskOutcome) -> Self {
        match outcome {
            TaskOutcome::Finished => SubagentStatus::Finished,
            TaskOutcome::Failed => SubagentStatus::Failed,
            TaskOutcome::Stopped => SubagentStatus::Stopped,
            TaskOutcome::Unknown => SubagentStatus::Unknown,
        }
    }
}

/// Every change to a subagent's record goes to every client, so the hub keeps only a few calls and cuts what each wrote
/// and what came back short. A call is whole, so a write's holds the file it wrote.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Lately {
    /// Oldest first.
    #[serde(default)]
    #[n(1)]
    pub calls: Vec<LatelyCall>,
    #[serde(default)]
    #[n(2)]
    pub since: Option<Said>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LatelyCall {
    /// What it wrote just before the call.
    #[serde(default)]
    #[n(1)]
    pub before: Option<Said>,
    #[n(2)]
    pub id: ToolUseId,
    #[n(3)]
    #[cbor(with = "crate::client::reader::agent")]
    pub call: crate::capability::calls::Call,
    #[serde(default)]
    #[n(4)]
    pub result: Option<LatelyResult>,
}

/// The hub may cut short each text the output holds, keeping its start, and says so in `cut`. What it changed in a file
/// is always `None`, since that can be as long as the file.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LatelyResult {
    #[n(1)]
    #[cbor(with = "crate::client::reader::agent")]
    pub output: crate::capability::calls::CallOutput,
    #[serde(default)]
    #[n(2)]
    pub is_error: bool,
    /// A client draws a cut output only when it says what went wrong, since the start of a long read would say it read
    /// fewer lines than it did.
    #[serde(default)]
    #[n(3)]
    pub cut: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[n(4)]
    pub images: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub denied: Option<Denied>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Said {
    #[n(1)]
    pub text: String,
    /// `text` is only its start.
    #[serde(default)]
    #[n(2)]
    pub cut: bool,
}
