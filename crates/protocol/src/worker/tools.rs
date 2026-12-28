use serde::{Deserialize, Serialize};

/// Serves tools over MCP on 127.0.0.1, on `port` if it's free and on one the system picks if not, or if there's none.
/// Once serving, it replies with the port it's already on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServeTools {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolsServing {
    pub port: u16,
}

crate::tokens!(
    /// Kept out of logs, though it's only as secret as the agent's own files, since its config holds it.
    ToolsToken,
);

/// The CLI puts it in each tool's name, such as `mcp__roundhouse__get_pull_requests`, so none of the hub's tool
/// servers is called it.
pub const TOOLS_SERVER: &str = "roundhouse";

/// The worker's second server, whose tools act in the hub's browser, which an agent has while the hub's browser is on.
/// None of the hub's tool servers is called it either.
pub const BROWSER_SERVER: &str = "browser";

/// The worker's third server, whose tools use the apps on the worker's machine through a helper for each chat.
pub const COMPUTER_SERVER: &str = "computer";

/// The tool by which older workers waited on pull requests, before they followed them. A CLI resumed from then can
/// still list a task it started, which an adapter tells from the agent's other work in the background by this name.
pub const WAITS_TOOL: &str = "wait_for_pull_requests";

/// Served before that one, and told apart the same way.
pub const WAIT_TOOL: &str = "wait_for_pull_request";

/// The hub leaves a project change open for a person to review. The forwarding worker allows
/// this much extra time before applying its usual deadline for an answer.
pub const PROJECT_REVIEW: std::time::Duration = std::time::Duration::from_mins(30);

pub const ASK_QUESTION: &str = "ask_question";
pub const WITHDRAW_QUESTION: &str = "withdraw_question";
pub const ASK_PARENT: &str =
    "Only the main agent can ask or withdraw questions. Bring this decision to your parent agent.";

pub fn is_question_tool(name: &str) -> bool {
    matches!(name, ASK_QUESTION | WITHDRAW_QUESTION)
}

pub const PROPOSE: &str = "propose";
pub const REVISE_PROPOSAL: &str = "revise_proposal";
pub const WITHDRAW_PROPOSAL: &str = "withdraw_proposal";

/// Those that change a proposal of the agent that calls them.
pub fn is_proposal_tool(name: &str) -> bool {
    matches!(name, PROPOSE | REVISE_PROPOSAL | WITHDRAW_PROPOSAL)
}

pub const UPDATE_PROJECT: &str = "update_project";

/// One authenticated POST to the built-in `roundhouse` server. The worker forwards only the MCP headers.
/// The key stays with this request across reconnects even for CLIs that provide no tool use ID.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ForwardMcp {
    pub key: crate::model::AskKey,
    pub headers: crate::mcp::Headers,
    /// For discovery, the run offering chat questions. For asking or withdrawing, the run whose adapter
    /// verified the main agent made this call. Never taken from the agent's arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_run: Option<crate::model::RunId>,
    pub body: String,
}

impl ForwardMcp {
    pub fn waits_for_review(&self) -> bool {
        self.calls(UPDATE_PROJECT)
    }

    /// Whether it's a call of the tool named `tool`.
    pub fn calls(&self, tool: &str) -> bool {
        use crate::mcp::{Request, Said};
        // Older clients supply the tool name only in the body.
        match &self.headers.name {
            Said::Value(name) => name == tool,
            Said::Nothing => Request::read(&self.headers, self.body.as_bytes()).is_ok_and(|request| {
                request.method == "tools/call"
                    && request.params.get("name").and_then(serde_json::Value::as_str) == Some(tool)
            }),
            Said::Unreadable => false,
        }
    }
}

/// One batch can carry 128 MiB, about 179 MB as base64. At 6 Mbit/s the transfer alone takes four minutes.
/// Leave another minute to read and encode the files. Only the call that requested files gets this extra time.
pub const TOOL_FILE_TRANSFER: std::time::Duration = std::time::Duration::from_mins(5);

/// The worker resolves the worktree from the pending request, never from a path supplied by the hub.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ReadToolFiles {
    pub session_id: crate::model::SessionId,
    /// The worker's key for the original POST, even when the CLI supplied its own tool use ID.
    pub key: crate::model::AskKey,
    pub paths: Vec<String>,
    pub kind: ToolFileKind,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolFileKind {
    /// Fail the batch if any file can't be attached.
    Required,
    /// Omit missing files and anything that can't be displayed as an image or video.
    AvailableMedia,
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolFile {
    /// The requested path, so a partial reply still identifies files with the same name in different folders.
    pub path: String,
    pub contents: crate::attachment::NewAttachment,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ToolFiles {
    pub files: Vec<ToolFile>,
}
