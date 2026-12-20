use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::model::{ClientMessageId, QueuedPrompt, Session, SessionId};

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

    /// What's being queued from here for `session` and isn't on its record yet, oldest first: each prompt
    /// [`Connection::start_queueing`] was given, until its reply is received.
    pub fn queueing(&self, session: &Session) -> Vec<QueuedPrompt> {
        self.lasting().queueing(session)
    }
}

impl Lasting {
    pub(crate) fn queueing(&self, session: &Session) -> Vec<QueuedPrompt> {
        let on_record = |prompt: &QueuedPrompt| session.queued.iter().any(|q| q.client_msg_id == prompt.client_msg_id);
        let queueing = self.queueing.0.lock();
        let prompts = queueing.get(&session.id).into_iter().flatten();
        prompts.filter(|prompt| !on_record(prompt)).cloned().collect()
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
