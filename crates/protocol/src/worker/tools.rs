use serde::{Deserialize, Serialize};

use super::{Reply, Request, WorkerRequest, WorkerResponse};

/// Serves tools over MCP on 127.0.0.1, on `port` if it's free and on one the system picks if not, or if there's none.
/// Once serving, it replies with the port it's already on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ServeTools {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl Request for ServeTools {
    type Reply = ToolsServing;

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::ServeTools(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolsServing {
    pub port: u16,
}

impl Reply for ToolsServing {
    fn read(response: WorkerResponse) -> Result<Self, WorkerResponse> {
        let WorkerResponse::ToolsServing(serving) = response else { return Err(response) };
        Ok(serving)
    }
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
