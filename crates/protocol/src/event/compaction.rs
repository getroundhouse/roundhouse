use serde::{Deserialize, Serialize};

/// One recorded before this was kept reads as `Unknown`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum CompactionOutcome {
    /// The agent carries on from `summary` in place of what it held.
    Compacted {
        #[serde(default)]
        by: CompactedBy,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        took_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// The agent doesn't say who started it.
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    #[default]
    #[serde(other)]
    Unknown,
}

/// `Unknown` too where the agent didn't say.
#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompactedBy {
    /// Someone asked, such as with `/compact`.
    #[n(1)]
    Asked,
    /// The agent, as its context filled.
    #[n(2)]
    Agent,
    #[default]
    #[serde(other)]
    #[n(3)]
    Unknown,
}
