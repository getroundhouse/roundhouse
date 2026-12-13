//! MCP 2025-06-18, which Codex speaks. It has no tasks extension, which none of its tools needs.

use serde_json::{Map, Value, json};

use super::super::{browser, computer, diff_comments, follows, project, proposals, pull_request, workspaces};
use super::wire::{Code, Headers, RpcError, Said, agrees, listed, unsupported};
use super::{Called, Served};
use crate::asks::Asks;
use crate::tools::{Caller, Tools};

pub(super) const VERSION: &str = "2025-06-18";

const INSTRUCTIONS: &str = "Read workspaces, changes and chat history across this project. Use the links tools return. \
    Roundhouse also has tools for the pull request of the branch checked out in this workspace, for \
    following pull requests in this workspace's repository until their checks pass or they merge, for the \
    comments the person has left on this workspace's diff, and for proposing a decision too large for a question, \
    which the person answers in a separate tab. For anything about a pull request, look among these before you use \
    `gh` or write your own loop.";

pub(super) async fn request(
    served: Served,
    tools: &Tools,
    caller: &Caller,
    headers: &Headers,
    method: &str,
    params: &Map<String, Value>,
) -> Result<Value, RpcError> {
    let (session_id, asks) = (&caller.session_id, &*tools.asks);
    if method == "initialize" {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        if headers.version != Said::Nothing {
            agrees("MCP-Protocol-Version", &headers.version, requested)?;
        }
        if requested != Some(VERSION) {
            return Err(unsupported(requested));
        }
        let instructions = match served {
            Served::Roundhouse => INSTRUCTIONS,
            Served::Browser => browser::INSTRUCTIONS,
            Served::Computer => computer::INSTRUCTIONS,
        };
        return Ok(json!({"protocolVersion":VERSION,"capabilities":{"tools":{}},
            "serverInfo":{"name":served.name(),"version":tools.build.version()},"instructions":instructions}));
    }
    agrees("MCP-Protocol-Version", &headers.version, Some(VERSION))?;
    match (served, method) {
        (_, "ping") => Ok(json!({})),
        (Served::Roundhouse, "tools/list") => Ok(json!({ "tools": definitions() })),
        (Served::Browser, "tools/list") => Ok(json!({ "tools": browser::definitions() })),
        (Served::Computer, "tools/list") => Ok(json!({ "tools": computer::definitions() })),
        (Served::Roundhouse, "tools/call") => call(asks, caller, params).await.map(|result| result.legacy()),
        (Served::Browser, "tools/call") => browser::call(asks, session_id, params).await.map(|result| result.legacy()),
        (Served::Computer, "tools/call") => {
            computer::call(&tools.computers, asks, caller, params).await.map(|result| result.legacy())
        }
        _ => Err(RpcError::new(Code::MethodNotFound, format!("there's no method {method} here"))),
    }
}

async fn call(asks: &Asks, caller: &Caller, params: &Map<String, Value>) -> Result<Called, RpcError> {
    let session_id = &caller.session_id;
    let name = params.get("name").and_then(Value::as_str);
    if let Some(read) = name.and_then(crate::tools::reads::Read::named) {
        return Ok(read.call(asks, session_id, params).await);
    }
    Ok(match name {
        Some(pull_request::NAME) => pull_request::call(asks, session_id).await,
        Some(diff_comments::NAME) => diff_comments::call(asks, session_id).await,
        Some(proposals::PROPOSE) => proposals::propose(asks, caller, params).await,
        Some(proposals::REVISE) => proposals::revise(asks, caller, params).await,
        Some(proposals::WITHDRAW) => proposals::withdraw(asks, caller, params).await,
        Some(proposals::GET) => proposals::get(asks, session_id, params).await,
        Some(project::NAME) => project::call(asks, session_id).await,
        Some(follows::FOLLOW) => follows::follow(asks, session_id, params).await,
        Some(follows::STOP) => follows::stop(asks, session_id, params).await,
        Some(workspaces::START) => workspaces::start(asks, caller, params).await,
        _ => {
            let tools = definitions();
            let offered: Vec<&str> = tools.iter().filter_map(|tool| tool["name"].as_str()).collect();
            let offered = format!("this protocol offers only {}", offered.join(", "));
            return Err(RpcError::new(Code::InvalidParams, offered));
        }
    })
}

pub(super) fn definitions() -> Vec<Value> {
    listed(pull_request::definition())
}
