use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum Item {
    UserMessage {},
    AgentMessage {
        id: String,
        text: String,
    },
    Reasoning {
        id: String,
        #[serde(default)]
        summary: Vec<String>,
    },
    Plan {
        id: String,
        text: String,
    },
    CommandExecution(CommandExecution),
    CollabAgentToolCall(super::collaboration::Collaboration),
    SubAgentActivity(crate::codex::subagents::Activity),
    FileChange {
        id: String,
        changes: Vec<Change>,
        status: Status,
    },
    McpToolCall {
        id: String,
        server: String,
        tool: String,
        arguments: Value,
        status: Status,
        result: Option<Value>,
        error: Option<Value>,
    },
    ImageView {
        id: String,
        path: String,
    },
    ImageGeneration(super::images::Made),
    Sleep {
        id: String,
        #[serde(rename = "durationMs")]
        duration_ms: u64,
    },
    WebSearch(super::web::Searched),
    ContextCompaction {
        #[serde(rename = "startedAtMs")]
        started_at_ms: Option<u64>,
        #[serde(rename = "completedAtMs")]
        completed_at_ms: Option<u64>,
    },
    #[serde(other)]
    Unknown,
}

impl Item {
    pub(super) fn starts_work(&self) -> bool {
        match self {
            Self::AgentMessage { .. }
            | Self::Reasoning { .. }
            | Self::Plan { .. }
            | Self::CommandExecution(_)
            | Self::CollabAgentToolCall(_)
            | Self::FileChange { .. }
            | Self::McpToolCall { .. }
            | Self::ImageView { .. }
            | Self::ImageGeneration(_)
            | Self::Sleep { .. }
            | Self::WebSearch(_) => true,
            Self::UserMessage {} | Self::SubAgentActivity(_) | Self::ContextCompaction { .. } | Self::Unknown => false,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    InProgress,
    Completed,
    Failed,
    Declined,
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub(super) struct Change {
    pub(super) path: String,
    pub(super) diff: String,
    pub(super) kind: ChangeKind,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub(super) enum ChangeKind {
    Add,
    Delete,
    Update {
        move_path: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
pub(super) struct CommandExecution {
    pub(super) id: String,
    pub(super) command: String,
    pub(super) cwd: String,
    #[serde(rename = "processId")]
    pub(super) process_id: Option<crate::codex::state::ProcessId>,
    #[serde(rename = "aggregatedOutput")]
    pub(super) output: Option<String>,
    #[serde(rename = "exitCode")]
    pub(super) exit_code: Option<i32>,
    #[serde(rename = "durationMs")]
    pub(super) duration_ms: Option<u64>,
    pub(super) status: Status,
}
