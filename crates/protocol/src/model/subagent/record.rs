use serde::{Deserialize, Serialize};

use crate::attachment::Attachment;
use crate::event::{Denied, TaskOutcome};
use crate::model::{ModelName, Rev, SessionId, SubagentId, ToolUseId};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Subagent {
    pub session_id: SessionId,
    pub id: SubagentId,
    pub call: ToolUseId,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub in_background: bool,
    /// As its newest reply named it. `None` until it's replied, and for one that replied before this was kept.
    #[serde(default)]
    pub model: Option<ModelName>,
    pub status: SubagentStatus,
    /// When it started, or started again once it had ended, so how long it's been at it, or took, is from then.
    pub started_at_ms: i64,
    #[serde(default)]
    pub ended_at_ms: Option<i64>,
    /// As its agent last counted them, not what its requests took in all, so it can fall, as when the subagent
    /// compacts. `None` until the agent says, from an agent that can't say, and for one that ended before this was
    /// kept.
    #[serde(default)]
    pub context_tokens: Option<u64>,
    #[serde(default)]
    pub calls: u32,
    /// Emptied when it ends. `None` until it's done something, and where the hub can't read what it stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lately: Option<Lately>,
    #[serde(default)]
    pub report: Option<String>,
    pub rev: Rev,
}

impl Subagent {
    /// The one with that ID, or else the one the call it names started, since a client names a subagent by its call
    /// until it has its record. The hub finds one the same way in SQL, which its store's tests hold to this.
    #[cfg(any(test, feature = "testing"))]
    pub fn named<'a>(subagents: &'a [Subagent], named: &SubagentId) -> Option<&'a Subagent> {
        let by_call = || subagents.iter().find(|subagent| SubagentId::of_call(&subagent.call) == *named);
        subagents.iter().find(|subagent| subagent.id == *named).or_else(by_call)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubagentStatus {
    Working,
    Finished,
    Failed,
    /// The agent stopped it, or it went with the agent.
    Stopped,
    #[serde(other)]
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
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Lately {
    /// Oldest first.
    #[serde(default)]
    pub calls: Vec<LatelyCall>,
    #[serde(default)]
    pub since: Option<Said>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LatelyCall {
    /// What it wrote just before the call.
    #[serde(default)]
    pub before: Option<Said>,
    pub id: ToolUseId,
    pub call: crate::capability::calls::Call,
    #[serde(default)]
    pub result: Option<LatelyResult>,
}

/// The hub may cut short each text the output holds, keeping its start, and says so in `cut`. What it changed in a file
/// is always `None`, since that can be as long as the file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LatelyResult {
    pub output: crate::capability::calls::CallOutput,
    #[serde(default)]
    pub is_error: bool,
    /// A client draws a cut output only when it says what went wrong, since the start of a long read would say it read
    /// fewer lines than it did.
    #[serde(default)]
    pub cut: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub denied: Option<Denied>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Said {
    pub text: String,
    /// `text` is only its start.
    #[serde(default)]
    pub cut: bool,
}
