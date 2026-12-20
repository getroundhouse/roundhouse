use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::attachment::Attachment;
use crate::event::FileChange;
use crate::model::TaskId;

/// What a client draws. The words the model read are the raw line's, or [`CallOutput::Words`] for a kind with nothing
/// more to say.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CallOutput {
    Command(CommandOutput),
    Lines(Lines),
    Image {
        image: Attachment,
        /// As the model rewrote it, for one it made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
    },
    Document {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<u32>,
    },
    /// In the order the call named them.
    Changed {
        files: Vec<FileOutcome>,
    },
    Found(Found),
    Paths(Paths),
    /// The page itself, or what the tool's model said of it.
    Page {
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<u16>,
        text: String,
    },
    WebResults {
        results: Vec<WebResult>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    Report {
        report: String,
    },
    Mcp {
        content: Vec<McpContent>,
        /// What the hub's browser said the call did, which a chat shows as the call's line. The agent was given it as
        /// the first of the result's texts, which `content` then leaves out. `None` for any other server's call, and
        /// where the agent's CLI joins a result's texts into one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// `None` where it gave none, or gave `null`, which reads back as none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured: Option<Value>,
    },
    /// The words the agent was told, without what its CLI wraps a failure in. Also for a call the adapter no longer
    /// knows, unless the words say how a command exited, and for a search's lines with context, which [`Found`] doesn't
    /// hold.
    Words {
        text: String,
    },
    /// Only for the model, as the reply of Claude's advisor can be.
    Encrypted,
    /// How it ends is said elsewhere: as the task the hub lists for it ends, or for a subagent, in its report. A
    /// command says it in [`Ended`] instead.
    Backgrounded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task: Option<TaskId>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    /// Its errors among the rest in the order they came, as far as the agent kept it.
    pub output: String,
    /// `None` where the agent doesn't say, or the command hasn't ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
    #[serde(flatten)]
    pub ended: Ended,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Truncated>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "ended", rename_all = "snake_case")]
pub enum Ended {
    Exited,
    TimedOut,
    Stopped,
    Backgrounded {
        task: TaskId,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Truncated {
    /// A file the agent can read with the whole of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_at: Option<String>,
}

/// Without the line numbers an agent puts in front of each.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Lines {
    /// From 1.
    pub first: u32,
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileOutcome {
    pub path: String,
    /// `None` where the agent doesn't say, as [`super::Capability::FileChanges`] says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<FileChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
    /// See [`super::Capability::Diagnostics`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// From 1.
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    pub message: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "found", rename_all = "snake_case")]
pub enum Found {
    Lines {
        lines: Vec<FoundLine>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        truncated: bool,
    },
    Files(Paths),
    Count {
        matches: u64,
        files: u64,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    pub paths: Vec<String>,
    /// The agent found more than it listed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FoundLine {
    pub path: String,
    /// From 1.
    pub line: u32,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct WebResult {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpContent {
    Text {
        text: String,
    },
    Image {
        image: Attachment,
    },
    Resource {
        uri: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// Kept as the server sent it, but with each long string cut short, so bytes a block carries as base64 don't put
    /// megabytes into the log.
    Other {
        value: Value,
    },
    #[serde(other)]
    Unknown,
}
