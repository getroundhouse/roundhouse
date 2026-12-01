use serde::{Deserialize, Serialize};

use crate::model::ToolUseId;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub allowed: Allowed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<Risk>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Allowed {
    Yes,
    No,
    /// The use didn't go ahead.
    TimedOut,
    #[serde(other)]
    Unknown,
}

/// It has no order of its own, since one from a newer peer can't be placed.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
    Critical,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Denied {
    pub call: ToolUseId,
    pub by: DeniedBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DeniedBy {
    Mode,
    Rule,
    Reviewer,
    Hook,
    #[serde(other)]
    Unknown,
}
