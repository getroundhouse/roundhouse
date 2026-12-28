use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::chat_view::ChatView;
use protocol::model::{ClientMessageId, QueuedPrompt, SessionId};

use super::{Connection, Lasting};

#[derive(Default)]
pub(crate) struct Queueing(Mutex<HashMap<SessionId, Vec<QueuedPrompt>>>);

pub(crate) struct Shown {
    queueing: Arc<Queueing>,
    session_id: SessionId,
    client_msg_id: ClientMessageId,
}

impl Connection {
    /// Shows `prompt` at the end of the chat's queue until what this returns is dropped.
    pub(crate) fn show_queueing(&self, session_id: &SessionId, prompt: QueuedPrompt) -> Shown {
        let client_msg_id = prompt.client_msg_id.clone();
        let queueing = self.lasting().queueing;
        queueing.0.lock().entry(session_id.clone()).or_default().push(prompt);
        Shown { queueing, session_id: session_id.clone(), client_msg_id }
    }

    /// What's being queued from here for `session` and isn't in its `view` yet, oldest first: each prompt
    /// [`Connection::start_queueing`] was given, until its reply is received.
    pub fn queueing(&self, session: &SessionId, view: Option<&ChatView>) -> Vec<QueuedPrompt> {
        self.lasting().queueing(session, view)
    }
}

impl Lasting {
    pub(crate) fn queueing(&self, session: &SessionId, view: Option<&ChatView>) -> Vec<QueuedPrompt> {
        let known = |prompt: &QueuedPrompt| {
            view.is_some_and(|view| view.prompts.iter().any(|entry| entry.id() == &prompt.client_msg_id))
        };
        let queueing = self.queueing.0.lock();
        let prompts = queueing.get(session).into_iter().flatten();
        prompts.filter(|prompt| !known(prompt)).cloned().collect()
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        let mut queueing = self.queueing.0.lock();
        let Some(prompts) = queueing.get_mut(&self.session_id) else { return };
        prompts.retain(|prompt| prompt.client_msg_id != self.client_msg_id);
        if prompts.is_empty() {
            queueing.remove(&self.session_id);
        }
    }
}
