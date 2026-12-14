use protocol::client::{ApiError, ErrorCode};
use serde_json::{Map, Value, json};

use crate::error::internal;
use crate::hub::tools::mcp::{Called, Caller, call_of, messages, schema};
use crate::store::operations::Saved;

pub(in crate::hub::tools::mcp) const CHAT: &str = "follow_chat";

const DESCRIPTION: &str = "Follow another open chat in this project. Hear about future turn endings, questions, \
    proposals, approval requests and failures. Use get_chat for current state. A turn can end with work still running. \
    Following again returns the same follow_id. Use stop_following when done. Closing either chat or archiving its \
    workspace also ends the follow.";

pub(in crate::hub::tools::mcp) fn option() -> Value {
    json!({
        "type": "boolean", "default": false,
        "description": "Follow the receiving chat before it can act on this prompt. Reuses an existing follow. \
            False leaves it alone."
    })
}

pub(super) fn definition() -> Value {
    let chat = schema::object(&["chat"], json!({"chat":schema::link("chat")}));
    json!({
        "name": CHAT, "title": "Follow a chat", "description": DESCRIPTION,
        "inputSchema": chat, "outputSchema": super::schemas::receipt(chat.clone()),
        "annotations": {"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
    })
}

pub(in crate::hub::tools::mcp) async fn chat(caller: &Caller<'_>, params: &Map<String, Value>) -> Called {
    match start(caller, params).await {
        Ok((body, follow)) => super::receipt(body, &follow),
        Err(e) => messages::answer(Err(e)),
    }
}

async fn start(caller: &Caller<'_>, params: &Map<String, Value>) -> Result<(Value, protocol::model::Follow), ApiError> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        chat: String,
    }
    let input: Input = serde_json::from_value(params.get("arguments").cloned().unwrap_or_default())
        .map_err(|e| ApiError::new(ErrorCode::InvalidRequest, e.to_string()))?;
    let chat = messages::chat_link(&input.chat)?;
    let saved = caller
        .write_chat(CHAT, call_of(params).as_ref(), chat, async |chat, op| {
            messages::target(caller, &chat).await?;
            let id = caller.session.id.clone();
            op.run(caller.hub.committing(move |store| store.follow_chat(&id, &chat))).await
        })
        .await?;
    let Saved::Follow(id) = saved else { return Err(internal("wrong receipt for a chat follow")) };
    let follow = caller.hub.blocking(move |store| store.follow(&id)).await?;
    caller.hub.announce_follows(&caller.session.id).await;
    Ok((json!({"chat":input.chat}), follow))
}
