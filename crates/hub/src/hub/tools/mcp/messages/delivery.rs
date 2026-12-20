use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{ClientMessageId, QueueDelivery, QueueIntent, QueuedPrompt, SessionId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::ToolFileKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::super::Caller;
use crate::attachment_files::FileFor;
use crate::error::internal;
use crate::hub::attachments::checked_files;
use crate::hub::tools::reads::status;
use crate::hub::{Hub, new_id};
use crate::session::Command;
use crate::store::operations::{Operation, Saved};

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Deliver {
    #[default]
    Steer,
    Queue,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Message {
    pub(super) chat: String,
    text: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    follow: bool,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    deliver: Deliver,
}

pub(super) async fn queue(
    caller: &Caller<'_>,
    chat: &SessionId,
    message: Message,
    operation: Operation,
) -> Result<Saved, ApiError> {
    let hub = caller.hub;
    let mut prompt = Prompt::carrying(message.text, message.files);
    prompt.check()?;
    let delivery = match message.deliver {
        Deliver::Steer => QueueDelivery::Steer,
        Deliver::Queue => QueueDelivery::Queue,
    };
    let session = hub.live_session(chat).await?;
    let paths = std::mem::take(&mut prompt.files);
    let files = caller.files(ToolFileKind::Required, paths).await?;
    // Fresh IDs keep incoming files from overwriting attachments already in the receiving chat.
    let files: Vec<_> = files
        .into_iter()
        .map(|mut file| {
            file.contents.attachment.id = new_id().into();
            file.contents
        })
        .collect();
    checked_files(&files)?;
    let ids: Vec<_> = files.iter().map(|file| file.attachment.id.clone()).collect();
    let folder = FileFor::Session(chat.clone());
    let client_msg_id: ClientMessageId = new_id().into();
    let follower = message.follow.then(|| caller.session.id.clone());
    let result = async {
        let files = hub.keep_prompt_files(&folder, files).await?;
        let prompt = prompt.with_files(files);
        prompt.check()?;
        let from = PromptFrom::Session { session: caller.session.id.clone() };
        let queued =
            QueuedPrompt { intent: Some(QueueIntent::chat(delivery)), client_msg_id, prompt, from, compaction: None };
        let id = chat.clone();
        let (saved, queued) = operation
            .run(session.queue_with(move |store| store.queue_message(&id, &queued, follower.as_ref())))
            .await?;
        queued.map(|_| saved).ok_or_else(|| ApiError::new(ErrorCode::Conflict, "that chat is no longer available"))
    }
    .await;
    let saved = match result {
        Ok(saved) => saved,
        Err(error) => {
            hub.let_go_of_bytes(&folder, &ids).await;
            return Err(error);
        }
    };
    let between_turns = delivery == QueueDelivery::Queue;
    let (reply, checked) = oneshot::channel();
    session.command(Command::DeliverMessage { between_turns, reply }).await?;
    checked.await.map_err(|_| internal("the session has stopped"))?;
    Ok(saved)
}

pub(super) async fn report(hub: &Hub, chat: SessionId, id: ClientMessageId) -> Result<Value, ApiError> {
    let session = hub.session_get(chat.clone()).await?;
    let mut result = json!({"chat":Link::Session(chat.clone()).to_string(), "status":status(&session)});
    if session.queued.iter().any(|q| q.client_msg_id == id) {
        result["delivery"] = json!("queued");
        result["queued_prompt_id"] = json!(id);
    } else if hub.blocking(move |store| store.sent_at(&chat, &id)).await?.is_some() {
        result["delivery"] = json!("sent");
    } else {
        return Err(ApiError::new(ErrorCode::Conflict, "that prompt was removed from the queue"));
    }
    Ok(result)
}
