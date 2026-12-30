use protocol::client::{ApiError, ErrorCode};
use protocol::link::Link;
use protocol::model::{ChatId, ClientMessageId};
use protocol::prompt::{Prompt, PromptFrom};
use protocol::worker::ToolFileKind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::Caller;
use crate::attachment_files::FileFor;
use crate::hub::attachments::checked_files;
use crate::hub::{Hub, new_id};
use crate::scheduling::{Submission, Timing};
use crate::store::operations::{Operation, Saved};
use crate::store::scheduling::MessageDelivery;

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
    target: &crate::store::Chat,
    message: Message,
    operation: Operation,
) -> Result<Saved, ApiError> {
    let hub = caller.hub;
    let chat = &target.id;
    let mut prompt = Prompt::carrying(message.text, message.files);
    prompt.check()?;
    let timing = match message.deliver {
        Deliver::Steer => Timing::Now,
        Deliver::Queue => Timing::Later,
    };
    let owner = hub.scheduler(chat).await?;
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
    let folder = FileFor::Chat(chat.clone());
    let follower = message.follow.then(|| caller.chat.chat_id.clone());
    let result = async {
        let files = hub.keep_prompt_files(&folder, files).await?;
        let prompt = prompt.with_files(ids.clone());
        prompt.check()?;
        let from = PromptFrom::Chat { chat: caller.chat.chat_id.clone() };
        let submission = Submission::new(new_id().into(), prompt, from, timing);
        let (saved, prompt) = operation.run(owner.message(submission, files, follower)).await?;
        hub.title_from_prompt(chat, &target.workspace_id, &prompt).await;
        Ok(saved)
    }
    .await;
    if result.is_err() {
        hub.let_go_of_bytes(&folder, &ids).await;
    }
    result
}

pub(super) async fn report(hub: &Hub, chat: ChatId, id: ClientMessageId) -> Result<Value, ApiError> {
    let status = hub.tool_status(chat.clone()).await?;
    let mut result = json!({"chat":Link::Chat(chat.clone()).to_string(), "status":status});
    let message = id.clone();
    match hub.blocking(move |store| store.message_delivery(&chat, &message)).await? {
        MessageDelivery::Queued => {
            result["delivery"] = json!("queued");
            result["queued_prompt_id"] = json!(id);
        }
        MessageDelivery::Sent(_) => result["delivery"] = json!("sent"),
        MessageDelivery::Removed => {
            return Err(ApiError::new(ErrorCode::Conflict, "that prompt was removed from the queue"));
        }
    }
    Ok(result)
}
