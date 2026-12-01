//! MCP 2025-06-18, which Codex speaks. It has no tasks extension, so it offers only the tools answered at once.

use super::super::{diff_comments, proposals, pull_request};
use super::wire::{Code, Headers, RpcError, Said, agrees, unsupported};
use crate::asks::Asks;
use crate::tools::Caller;
use protocol::Build;
use serde_json::{Map, Value, json};

pub(super) const VERSION: &str = "2025-06-18";

const INSTRUCTIONS: &str = "Roundhouse's tools, for the pull request of the branch checked out in this workspace, for \
    the comments the person has left on this workspace's diff, and for proposing a decision too large for a question, \
    which the person answers in a tab of its own. For anything about the pull request, look among these before you \
    use `gh` or write a loop of your own.";

pub(super) async fn request(
    asks: &Asks,
    build: Build,
    caller: &Caller,
    headers: &Headers,
    method: &str,
    params: &Map<String, Value>,
) -> Result<Value, RpcError> {
    let session_id = &caller.session_id;
    if method == "initialize" {
        let requested = params.get("protocolVersion").and_then(Value::as_str);
        if headers.version != Said::Nothing {
            agrees("MCP-Protocol-Version", &headers.version, requested)?;
        }
        if requested != Some(VERSION) {
            return Err(unsupported(requested));
        }
        return Ok(json!({"protocolVersion":VERSION,"capabilities":{"tools":{}},
            "serverInfo":{"name":"roundhouse","version":build.version()},"instructions":INSTRUCTIONS}));
    }
    agrees("MCP-Protocol-Version", &headers.version, Some(VERSION))?;
    match method {
        "ping" => Ok(json!({})),
        "tools/list" => {
            let mut tools = vec![pull_request::definition(), diff_comments::definition()];
            tools.extend(proposals::definitions());
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let result = match params.get("name").and_then(Value::as_str) {
                Some(pull_request::NAME) => pull_request::call(asks, session_id).await,
                Some(diff_comments::NAME) => diff_comments::call(asks, session_id).await,
                Some(proposals::PROPOSE) => proposals::propose(asks, caller, params).await,
                Some(proposals::REVISE) => proposals::revise(asks, caller, params).await,
                Some(proposals::WITHDRAW) => proposals::withdraw(asks, caller, params).await,
                Some(proposals::GET) => proposals::get(asks, session_id, params).await,
                _ => {
                    let offered = [
                        pull_request::NAME,
                        diff_comments::NAME,
                        proposals::PROPOSE,
                        proposals::REVISE,
                        proposals::WITHDRAW,
                        proposals::GET,
                    ];
                    let offered = format!("this protocol offers only {}", offered.join(", "));
                    return Err(RpcError::new(Code::InvalidParams, offered));
                }
            };
            Ok(json!({"content":[{"type":"text","text":result.text}],"isError":result.is_error}))
        }
        _ => Err(RpcError::new(Code::MethodNotFound, format!("there's no method {method} here"))),
    }
}
