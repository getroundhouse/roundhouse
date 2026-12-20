use serde::{Deserialize, Serialize};

use crate::model::ToolUseId;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub command: String,
    /// When that isn't the conversation's own directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub runs: Runs,
    /// They never say it does less than it does: each part holds only where its program does nothing else, and
    /// they're [`CommandPart::Other`] wherever the adapter can't tell. Empty where the adapter doesn't say.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<CommandPart>,
    /// Why it asks to run outside the sandbox, in the agent's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsandboxed: Option<String>,
}

impl Command {
    pub fn described(&self) -> Option<&str> {
        self.description.as_deref().map(str::trim).filter(|said| !said.is_empty())
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Runs {
    #[default]
    Waits,
    /// Left running as a background task, and the call ends at once.
    Background,
    Terminal,
    #[serde(other)]
    Unknown,
}

/// Its paths are as the command names them, from where it ran.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum CommandPart {
    /// Reads a file, as `cat` and `sed -n` do.
    Read { path: String },
    /// Lists what's in `path`, or where the command ran, as `ls` does.
    List { path: Option<String> },
    /// Searches what files hold, as `rg` and `grep` do. A search of names, as `find` and `fd` make, is
    /// [`CommandPart::Other`], since they can do more with what they find.
    Search { pattern: Option<String>, path: Option<String> },
    /// Says the command does more than the other parts say.
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WriteInput {
    pub command: ToolUseId,
    /// Can be nothing, to read what it has printed since.
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}
