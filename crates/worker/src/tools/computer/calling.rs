use base64::Engine as _;
use computer::{Answer, Png};
use protocol::attachment::MediaType;
use protocol::worker::{ComputerAllowed, PageImage, PageImageBytes, UseComputer};
use serde_json::{Map, Value};

use super::Computers;
use super::chats::Unanswered;
use super::definitions::Tool;
use super::input::action_of;
use crate::asks::Asks;
use crate::tools::Caller;
use crate::tools::input::Unread;
use crate::tools::mcp::{Called, Code, RpcError};

/// A tool that isn't one of these is refused as MCP refuses a call it can't take, and one that is, but was given what
/// it can't take or couldn't do what it's for, says why as its result. Each is asked of the hub first, which refuses
/// one while computer use is off. A refusal ends the chat's helper, so the apps it opened come back to the person's
/// screen. A call the hub doesn't answer does nothing and leaves the helper, since a hub restarting, as for an update,
/// would otherwise end every chat's. The answer's sentence for the chat's step isn't passed on, since nothing takes it
/// from the result until #3633.
pub(crate) async fn call(
    computers: &Computers,
    asks: &Asks,
    caller: &Caller,
    params: &Map<String, Value>,
) -> Result<Called, RpcError> {
    let action = match action_of(params, &caller.worktree) {
        Ok(action) => action,
        Err(Unread::Failed(why)) => return Ok(Called::failed(why.to_string())),
        Err(Unread::Unknown) => {
            let names = Tool::ALL.map(Tool::name).join(", ");
            return Err(RpcError::new(Code::InvalidParams, format!("this server offers only {names}")));
        }
    };
    if computers.run(caller).is_none() {
        return Ok(Called::failed(Unanswered::NotRunning.to_string()));
    }
    match asks.heard(caller.session_id.clone(), UseComputer {}).await {
        Ok(Ok(ComputerAllowed {})) => {}
        Ok(Err(refused)) => {
            computers.end(caller).await;
            return Ok(Called::failed(format!("Roundhouse's hub didn't allow it: {}", refused.message)));
        }
        Err(unheard) => return Ok(Called::failed(format!("Nothing was done, since {unheard}."))),
    }
    Ok(match computers.act(caller, action).await {
        Ok(answer) => called(answer),
        Err(why) => Called::failed(why.to_string()),
    })
}

fn called(answer: Answer) -> Called {
    let Answer { mut text, image, failed, summary: _ } = answer;
    let image = image.and_then(|Png(png)| {
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(png) else {
            text.push_str("\n\nThe screenshot came in a form that couldn't be read, so it isn't shown.");
            return None;
        };
        Some(PageImage { media_type: MediaType::Png, data: PageImageBytes::new(bytes) })
    });
    Called { summary: None, text, structured: None, image, is_error: failed }
}
