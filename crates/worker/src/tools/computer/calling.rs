use std::sync::Arc;

use base64::Engine as _;
use computer::{Answer, Png};
use protocol::attachment::MediaType;
use protocol::worker::computer::Permission;
use protocol::worker::{ComputerAllowed, PageImage, PageImageBytes, UseComputer};
use serde_json::{Map, Value};

use super::Computers;
use super::chats::Unanswered;
use super::definitions::Tool;
use super::input::action_of;
use crate::tools::Caller;
use crate::tools::hub::Link;
use crate::tools::input::Unread;
use crate::tools::mcp::{Called, Code, RpcError};

/// An explicit refusal returns the helper's windows to the person's screen. A missing reply or a
/// run the hub has yet to bind on a new link denies the call but leaves the helper alone.
pub(crate) async fn call(
    computers: &Arc<Computers>,
    link: Link<'_>,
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
    let Some(run) = computers.run(caller) else {
        return Ok(Called::failed(Unanswered::NotRunning.to_string()));
    };
    let chat = caller.session_id.clone();
    let answer = match link {
        Link::Six(asks) => match asks.heard(chat, UseComputer {}).await {
            Ok(Ok(ComputerAllowed {})) => computers.act(caller, action).await,
            Ok(Err(refused)) => {
                computers.end(caller, || true).await;
                return Ok(Called::failed(format!("Roundhouse's hub didn't allow it: {}", refused.message)));
            }
            Err(unheard) => return Ok(Called::failed(format!("Nothing was done, since {unheard}."))),
        },
        Link::Seven(None) => return Ok(Called::failed(Unanswered::Disconnected.to_string())),
        Link::Seven(Some(hub)) => {
            let permission = hub.computer_permission(chat, run).await;
            #[cfg(any(test, feature = "testing"))]
            computers.before_acting().await;
            let refusal = match permission {
                Ok(Permission::Allowed) => None,
                Ok(Permission::Disabled) => Some("Computer use is off."),
                Ok(Permission::ChatUnavailable) => {
                    return Ok(Called::failed(
                        "The hub couldn't confirm this chat's run. Nothing was done.".to_owned(),
                    ));
                }
                Ok(Permission::Unsupported) => Some("This worker has no workspace."),
                Err(rrpc::Error::Unauthorized) => Some("This worker no longer has access."),
                Err(why) => return Ok(Called::failed(format!("Nothing was done, since {why}."))),
            };
            if let Some(why) = refusal {
                computers.end(caller, || hub.is_current()).await;
                return Ok(Called::failed(format!("Roundhouse's hub didn't allow it. {why}")));
            }
            computers.act_on(caller, action, move || hub.is_current()).await
        }
    };
    Ok(match answer {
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
