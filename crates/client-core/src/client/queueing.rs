use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::prompts::PromptsClient;
use protocol::client::queue::{Queue, QueueRow};
use protocol::model::{ChatId, ClientMessageId, QueuedPrompt};

use super::{Connection, Lasting};
use crate::{Hub, Reply};

#[derive(Default)]
pub(crate) struct Queueing(Mutex<HashMap<ChatId, Vec<QueueRow>>>);

pub(crate) struct Shown {
    queueing: Arc<Queueing>,
    chat_id: ChatId,
    client_msg_id: ClientMessageId,
}

impl Connection {
    /// Shows `prompt` at the end of the chat's queue until what this returns is dropped.
    pub(crate) fn show_queueing(&self, chat_id: &ChatId, prompt: QueuedPrompt) -> Shown {
        let row = QueueRow::from(&prompt);
        let queueing = self.lasting().queueing;
        queueing.0.lock().entry(chat_id.clone()).or_default().push(row);
        Shown { queueing, chat_id: chat_id.clone(), client_msg_id: prompt.client_msg_id }
    }

    /// What's being queued from here for `chat` and isn't in its `view` yet, oldest first: each prompt
    /// [`Connection::start_queueing`] was given, until its reply is received.
    pub fn queueing(&self, chat: &ChatId, view: Option<&Queue>) -> Vec<QueueRow> {
        self.lasting().queueing(chat, view)
    }
}

impl Lasting {
    pub(crate) fn queueing(&self, chat: &ChatId, view: Option<&Queue>) -> Vec<QueueRow> {
        let known = |prompt: &QueueRow| {
            view.is_some_and(|view| {
                &view.chat == chat && view.rows.iter().any(|entry| entry.client_msg_id == prompt.client_msg_id)
            })
        };
        let queueing = self.queueing.0.lock();
        let prompts = queueing.get(chat).into_iter().flatten();
        prompts.filter(|prompt| !known(prompt)).cloned().collect()
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let mut queueing = self.queueing.0.lock();
        let Some(prompts) = queueing.get_mut(&self.chat_id) else { return };
        prompts.retain(|prompt| prompt.client_msg_id != self.client_msg_id);
        if prompts.is_empty() {
            queueing.remove(&self.chat_id);
        }
    }
}

impl Hub {
    /// Fetch the full prompt for the revision the person chose to edit. Dropping the reply cancels the read.
    pub fn read_queued(&self, chat: ChatId, id: ClientMessageId, revision: u64) -> Reply<QueuedPrompt> {
        self.schedule_read(|client| async move {
            let prompt = PromptsClient::new(client).read_queued(chat, id.clone(), revision).snapshot().await?;
            if prompt.client_msg_id != id || prompt.revision != revision {
                return Err(rrpc::Error::Malformed);
            }
            Ok(prompt)
        })
    }
}
