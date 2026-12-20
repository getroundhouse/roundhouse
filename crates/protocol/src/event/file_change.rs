use serde::{Deserialize, Serialize};

/// How a call changed a file, as its agent reported it, so a client shows the file's own line numbers rather than work
/// them out from the call.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FileChange {
    /// What the file holds is in the call that wrote it.
    Created,
    /// In order.
    Changed { hunks: Vec<Hunk> },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// In the file before, from 1.
    pub old_start: u32,
    /// In the file after, from 1.
    pub new_start: u32,
    pub lines: Vec<HunkLine>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HunkLine {
    pub mark: LineMark,
    /// Without the mark a unified diff puts before it.
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LineMark {
    Same,
    Removed,
    Added,
    #[serde(other)]
    Unknown,
}
