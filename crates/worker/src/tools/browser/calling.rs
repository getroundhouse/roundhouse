use std::fmt::Write as _;

use protocol::client::ErrorCode;
use protocol::model::SessionId;
use protocol::worker::{BrowserAnswer, BrowserToolName, UseBrowser};
use serde_json::{Map, Value};

use super::input::tool_of;
use crate::asks::Asks;
use crate::tools::input::Unread;
use crate::tools::mcp::{Called, Code, RpcError};
use crate::tools::{call_of, key_of};

/// A tool that isn't one of these is refused as MCP refuses a call it can't take, and one that is, but was given what
/// it can't take or couldn't do what it's for, says why as its result. A call that changes something is keyed, so the
/// hub does it once however often it's asked.
pub(crate) async fn call(asks: &Asks, session_id: &SessionId, params: &Map<String, Value>) -> Result<Called, RpcError> {
    let tool = match tool_of(params) {
        Ok(tool) => tool,
        Err(Unread::Failed(why)) => return Ok(Called::failed(why.to_string())),
        Err(Unread::Unknown) => {
            let names = BrowserToolName::ALL.map(BrowserToolName::name).join(", ");
            return Err(RpcError::new(Code::InvalidParams, format!("this server offers only {names}")));
        }
    };
    let key = tool.changes().then(|| key_of(call_of(params).as_ref()));
    Ok(match asks.ask(session_id.clone(), UseBrowser { tool, key }).await {
        Ok(answer) => called(answer),
        Err(e) if e.code == ErrorCode::Unsupported => {
            Called::failed(format!("Roundhouse's hub refused the call: {}", e.message))
        }
        Err(e) => Called::failed(format!("Roundhouse couldn't reach the browser: {}", e.message)),
    })
}

/// An image of a kind a model doesn't take, which only a newer hub could send, is left out, saying so.
fn called(answer: BrowserAnswer) -> Called {
    let BrowserAnswer { mut text, image, failed, summary } = answer;
    let image = match image {
        Some(image) if !image.media_type.is_bitmap() => {
            let _ = write!(text, "\n\nThe hub sent an image as {}, which isn't passed on.", image.media_type.mime());
            None
        }
        image => image,
    };
    Called { summary, text, structured: None, image, is_error: failed }
}
