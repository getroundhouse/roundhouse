//! The `browser` server's tools, which act in the hub's browser. The hub decides everything of them, such as which tab
//! is the chat's and whether the browser is on, so each call is an ask, and each answer is passed on as the hub said
//! it.

use super::mcp::{Called, Code, RpcError};
use crate::asks::Asks;
use protocol::model::SessionId;
use protocol::worker::{BrowserAnswer, BrowserTabId, BrowserTool, UseBrowser};
use serde_json::{Map, Value, json};
use std::fmt::Write as _;

pub(super) const TAKE_SCREENSHOT: &str = "take_screenshot";
pub(super) const TABS: &str = "tabs";

/// Told to the agent from its first turn, as Roundhouse's own server's are, and in both versions, since none of these
/// tools needs MCP's tasks.
pub(super) const INSTRUCTIONS: &str = "Chrome on the machine Roundhouse runs on, for pages a plain fetch can't read: \
    one that refuses the fetch, needs JavaScript, or needs clicking or typing. This chat has its own tab, in a session \
    this workspace's chats share, which is kept in memory only.";

const TAKE_SCREENSHOT_DESCRIPTION: &str = "Takes a screenshot of this chat's tab, as it shows now: what fits in its \
    window, as an image, with the page's title and address.";

const TABS_DESCRIPTION: &str = "Lists this workspace's tabs, each by its ID with its page's title and address, and \
    marks the one this chat acts on. Given `switch` with a tab's ID, this chat acts on that tab from now on, such as \
    one a page opened.";

pub(super) fn definitions() -> Vec<Value> {
    vec![
        json!({
            "name": TAKE_SCREENSHOT,
            "title": "Take a screenshot",
            "description": TAKE_SCREENSHOT_DESCRIPTION,
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            // What it shows is a page of the web's, as a tool that reads GitHub says. *Unconfirmed.*
            "annotations": { "readOnlyHint": true, "openWorldHint": true },
        }),
        json!({
            "name": TABS,
            "title": "List or switch tabs",
            "description": TABS_DESCRIPTION,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "switch": {
                        "type": "string",
                        "description": "The ID of one of the tabs, as they're listed, for this chat to act on from now on.",
                    },
                },
                "additionalProperties": false,
            },
            // It acts on the workspace's tabs alone. *Unconfirmed:* with an open world, Codex would ask before it, in
            // a plan, and Roundhouse refuses what Codex asks, so the call would fail.
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false },
        }),
    ]
}

/// A tool that isn't one of these is refused as MCP refuses a call it can't take, and one that is, but was given what
/// it can't take or couldn't do what it's for, says why as its result.
pub(super) async fn call(asks: &Asks, session_id: &SessionId, params: &Map<String, Value>) -> Result<Called, RpcError> {
    let input = params.get("arguments").and_then(Value::as_object);
    let tool = match params.get("name").and_then(Value::as_str) {
        Some(TAKE_SCREENSHOT) => BrowserTool::TakeScreenshot,
        Some(TABS) => match input.and_then(|input| input.get("switch")) {
            None | Some(Value::Null) => BrowserTool::Tabs { switch: None },
            Some(Value::String(to)) => BrowserTool::Tabs { switch: Some(BrowserTabId::new(to.as_str())) },
            Some(_) => return Ok(Called::failed("`switch` is a tab's ID, as they're listed.".to_string())),
        },
        _ => {
            return Err(RpcError::new(
                Code::InvalidParams,
                format!("this server offers only {TAKE_SCREENSHOT}, {TABS}"),
            ));
        }
    };
    Ok(match asks.ask(session_id.clone(), UseBrowser { tool }).await {
        Ok(answer) => called(answer),
        Err(e) => Called::failed(format!("Roundhouse couldn't reach the browser: {}", e.message)),
    })
}

/// An image of a kind a model doesn't take, which only a newer hub could send, is left out, saying so.
fn called(answer: BrowserAnswer) -> Called {
    let BrowserAnswer { mut text, image, failed } = answer;
    let image = match image {
        Some(image) if !image.media_type.is_bitmap() => {
            let _ = write!(text, "\n\nThe hub sent an image as {}, which isn't passed on.", image.media_type.mime());
            None
        }
        image => image,
    };
    Called { text, image, is_error: failed }
}
