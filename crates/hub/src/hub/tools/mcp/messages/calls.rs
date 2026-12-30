use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{ChatId, ClientMessageId};
use protocol::prompt::PromptFrom;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::super::{Called, Caller, call_of};
use super::delivery;
use crate::error::internal;
use crate::scheduling::{PromptEdit, PromptEditor};
use crate::store::operations::{Operation, Saved};

pub(in crate::hub::tools::mcp) const PROMPT: &str = "prompt_chat";
pub(in crate::hub::tools::mcp) const CHANGE: &str = "change_chat_queue";

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Change {
    Edit {
        chat: String,
        queued_prompt_id: ClientMessageId,
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
    },
    Remove {
        chat: String,
        queued_prompt_id: ClientMessageId,
    },
    SendNow {
        chat: String,
        queued_prompt_id: ClientMessageId,
    },
}

pub(in crate::hub::tools::mcp) fn args<A: serde::de::DeserializeOwned>(
    params: &Map<String, Value>,
) -> Result<A, ApiError> {
    serde_json::from_value(params.get("arguments").cloned().unwrap_or_default())
        .map_err(|error| ApiError::new(ErrorCode::InvalidRequest, error.to_string()))
}

pub(in crate::hub::tools::mcp) fn answer(result: Result<Value, ApiError>) -> Called {
    match result {
        Ok(record) => Called::record(record),
        Err(error) if error.code == ErrorCode::InvalidRequest => Called::error("invalid_input", error.message),
        Err(error) => Called::error("refused", error.message),
    }
}

pub(in crate::hub::tools::mcp) async fn prompt(
    caller: &Caller<'_>,
    params: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let message = args::<delivery::Message>(params)?;
    let chat = chat_link(&message.chat)?;
    let saved = caller
        .write_chat(PROMPT, call_of(params).as_ref(), message, async |message, operation| {
            let target = target(caller, &chat).await?;
            delivery::queue(caller, &target, message, operation).await
        })
        .await?;
    let (id, follow) = if let Saved::FollowedMessage(id, follow) = saved {
        (id, Some(follow))
    } else {
        let Saved::Message(id) = saved else { return Err(internal("wrong receipt for a message")) };
        (id, None)
    };
    let mut record = delivery::report(caller.hub, chat, id).await?;
    if let Some(follow) = follow {
        record["follow_id"] = json!(follow);
    }
    Ok(record)
}

pub(in crate::hub::tools::mcp) async fn change(
    caller: &Caller<'_>,
    params: &Map<String, Value>,
) -> Result<Value, ApiError> {
    let change = args::<Change>(params)?;
    let (link, id, action) = match &change {
        Change::Edit { chat, queued_prompt_id, .. } => (chat, queued_prompt_id, "edit"),
        Change::Remove { chat, queued_prompt_id } => (chat, queued_prompt_id, "remove"),
        Change::SendNow { chat, queued_prompt_id } => (chat, queued_prompt_id, "send_now"),
    };
    let chat = chat_link(link)?;
    if id.as_str().is_empty() {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "give queued_prompt_id from get_chat or prompt_chat"));
    }
    let id = id.clone();
    caller
        .write_chat(CHANGE, call_of(params).as_ref(), change, async |change, operation| {
            target(caller, &chat).await?;
            apply(caller, &chat, id, change, operation).await?;
            Ok(Saved::Chat(chat.clone()))
        })
        .await?;
    let status = caller.hub.tool_status(chat.clone()).await?;
    Ok(json!({"chat":Link::Chat(chat).to_string(), "action":action, "status":status}))
}

pub(in crate::hub::tools::mcp) fn chat_link(link: &str) -> Result<ChatId, ApiError> {
    let Ok(Link::Chat(chat)) = link.parse() else {
        return Err(ApiError::new(ErrorCode::InvalidRequest, "give a chat link from get_workspace or get_chat"));
    };
    Ok(chat)
}

pub(in crate::hub::tools::mcp) async fn target(
    caller: &Caller<'_>,
    chat: &ChatId,
) -> Result<crate::store::Chat, ApiError> {
    let chat = other_chat(caller, chat).await?;
    if !chat.is_open() {
        return Err(ApiError::new(ErrorCode::Conflict, "that chat is closed"));
    }
    Ok(chat)
}

pub(in crate::hub::tools::mcp) async fn other_chat(
    caller: &Caller<'_>,
    chat: &ChatId,
) -> Result<crate::store::Chat, ApiError> {
    if *chat == caller.chat.chat_id {
        return Err(ApiError::new(ErrorCode::Conflict, "choose another chat"));
    }
    let chat = caller.hub.target_chat(chat.clone()).await?;
    caller.hub.ready_workspace(&chat.workspace_id).await?;
    Ok(chat)
}

async fn apply(
    caller: &Caller<'_>,
    chat: &ChatId,
    client_msg_id: ClientMessageId,
    change: Change,
    operation: Operation,
) -> Result<(), ApiError> {
    let hub = caller.hub;
    let (chat, by) = (chat.clone(), caller.chat.chat_id.clone());
    match change {
        Change::Edit { text, revision, .. } => {
            let edit = PromptEdit {
                id: client_msg_id,
                revision: revision.unwrap_or_default(),
                text,
                editor: PromptEditor::Chat(by),
            };
            operation.run(hub.edit_queued(chat, edit)).await?;
        }
        Change::Remove { .. } => {
            operation.run(hub.withdraw_queued(chat, client_msg_id, PromptFrom::Chat { chat: by })).await?;
        }
        Change::SendNow { .. } => operation.run(hub.send_queued_now(chat, client_msg_id)).await?,
    }
    Ok(())
}
