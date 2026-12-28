use protocol::client::chat_view::{PromptRefusal, Saved, Timing};
use protocol::model::{AttachmentId, ClientMessageId, QueueIntent, QueuedPrompt, Seq, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::Hub;
use crate::attachments::FileToSend;
use crate::client::{ChatError, ClientError, Connection, OpenSession, Place, Reply, Shown, new_message_id};

pub struct Written {
    pub client_msg_id: ClientMessageId,
    pub prompt: Prompt<FileToSend>,
}

impl Written {
    pub fn new(prompt: Prompt<FileToSend>) -> Self {
        Self { client_msg_id: new_message_id(), prompt }
    }

    pub fn on_its_way(&self) -> QueuedPrompt {
        let files = self.prompt.files.iter().map(|file| file.attachment.clone()).collect();
        QueuedPrompt {
            intent: Some(QueueIntent::PERSON),
            client_msg_id: self.client_msg_id.clone(),
            prompt: self.prompt.carrying_too(files),
            from: PromptFrom::Person,
            compaction: None,
        }
    }
}

#[derive(Debug)]
pub struct NotTaken {
    pub error: ChatError,
    pub prompt: Prompt<FileToSend>,
}

pub struct Taking {
    pub(super) reply: Reply<Result<Saved, NotTaken>>,
    /// What was said, kept for when the call never ran and took its files with it.
    pub(super) said: Prompt<FileToSend>,
    pub(super) _shown: Option<Shown>,
}

impl Taking {
    fn handed_back(error: ClientError, prompt: Prompt<FileToSend>) -> Self {
        let said = prompt.carrying_too(Vec::new());
        Self { reply: Reply::now(Ok(Err(NotTaken { error: error.into(), prompt }))), said, _shown: None }
    }

    pub async fn recv(self) -> Result<Saved, NotTaken> {
        match self.reply.recv().await {
            Ok(taken) => taken,
            // Only a call that never ran ends here, and its files went with it.
            Err(error) => Err(NotTaken { error: error.into(), prompt: self.said }),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn wait(self) -> Result<Saved, NotTaken> {
        match self.reply.wait() {
            Ok(taken) => taken,
            Err(error) => Err(NotTaken { error: error.into(), prompt: self.said }),
        }
    }
}

/// Takes the prompt out of its chat when dropped, unless the hub recorded it, whose event takes it out instead. So a
/// refused one stops showing though nothing waits to hear, and so does one the hub queued, which the queue shows.
struct OnItsWay {
    pub(super) shown_in: OpenSession,
    pub(super) client_msg_id: ClientMessageId,
    pub(super) recorded: bool,
}

impl OnItsWay {
    fn recorded(&mut self, seq: Seq) {
        self.shown_in.recorded_at(&self.client_msg_id, seq);
        self.recorded = true;
    }
}

impl Drop for OnItsWay {
    fn drop(&mut self) {
        if !self.recorded {
            self.shown_in.remove_pending(&self.client_msg_id);
        }
    }
}

impl OpenSession {
    /// With a ready connection, marks the prompt [pending](crate::session_log::SessionLog::pending)
    /// and reserves its place in the chat's send order before returning. Otherwise returns the prompt immediately.
    pub fn start_sending(&self, written: Written) -> Taking {
        let connection = match self.hub.ready() {
            Ok(connection) => connection,
            Err(error) => return Taking::handed_back(error, written.prompt),
        };
        self.add_pending(written.on_its_way());
        let client_msg_id = written.client_msg_id.clone();
        let mut on_its_way = OnItsWay { shown_in: self.clone(), client_msg_id, recorded: false };
        connection.start_in_line(self.session_id(), written, move |connection, place, id, written| {
            let sent = connection.submit_in_line(place, id, written, Timing::Now);
            if let Ok(Saved::Sent { logged }) = &sent {
                on_its_way.recorded(*logged);
            }
            sent
        })
    }
}

impl Hub {
    /// Starts queueing a prompt on the connection that has caught up, as [`Hub::ask`] says, or hands it back at once
    /// without one.
    pub fn start_queueing(&self, id: &SessionId, written: Written) -> Taking {
        match self.ready() {
            Ok(connection) => connection.start_queueing(id, written),
            Err(error) => Taking::handed_back(error, written.prompt),
        }
    }
}

impl Connection {
    /// [`Connection::queueing`] shows it until its reply is received, or the [`Taking`] let go of.
    pub fn start_queueing(&self, id: &SessionId, written: Written) -> Taking {
        let shown = self.show_queueing(id, written.on_its_way());
        let queueing = self.start_in_line(id, written, |connection, place, id, written| {
            connection.submit_in_line(place, id, written, Timing::Later)
        });
        Taking { _shown: Some(shown), ..queueing }
    }

    /// A hub refuses a prompt naming a file it hasn't got, so the files go first, in order. The prompt is only
    /// borrowed, so a caller can offer it again if this fails, and its IDs mean nothing is recorded or added twice.
    pub fn send_prompt(&self, id: &SessionId, written: &Written) -> Result<Saved, ChatError> {
        self.submit_in_line(&self.line_up(id), id, written, Timing::Now)
    }

    pub(super) fn start_in_line(
        &self,
        id: &SessionId,
        written: Written,
        call: impl FnOnce(&Connection, &Place, &SessionId, &Written) -> Result<Saved, ChatError> + Send + 'static,
    ) -> Taking {
        let place = self.line_up(id);
        let (id, said) = (id.clone(), written.prompt.carrying_too(Vec::new()));
        let reply = self.start(move |connection| {
            let taken = call(connection, &place, &id, &written);
            Ok(taken.map_err(|error| NotTaken { error, prompt: written.prompt }))
        });
        Taking { reply, said, _shown: None }
    }

    fn submit_in_line(
        &self,
        place: &Place,
        id: &SessionId,
        written: &Written,
        timing: Timing,
    ) -> Result<Saved, ChatError> {
        let client_msg_id = &written.client_msg_id;
        self.carrying(place, id, &written.prompt, |carried| self.submit(id, client_msg_id.clone(), carried, timing))
    }

    /// A file this connection already gave the hub, such as one kept with a draft, isn't sent again. If the hub says
    /// one isn't there after all, each is added and the call made once more, which can't record it twice, since the
    /// hub refuses before it records anything.
    fn carrying(
        &self,
        place: &Place,
        id: &SessionId,
        prompt: &Prompt<FileToSend>,
        call: impl Fn(Prompt<AttachmentId>) -> Result<Saved, ChatError>,
    ) -> Result<Saved, ChatError> {
        prompt.check().map_err(protocol::client::ApiError::from).map_err(ClientError::from)?;
        let files = &prompt.files;
        let given: Vec<&FileToSend> = files.iter().filter(|file| self.has_given(id, &file.attachment.id)).collect();
        self.add_files(id, files.iter().filter(|file| !self.has_given(id, &file.attachment.id)))?;
        let carried = prompt.carrying_too(files.iter().map(|file| file.attachment.id.clone()).collect());
        place.wait_turn();
        match call(carried.clone()) {
            Err(ChatError::Refused(PromptRefusal::MissingFile)) if !given.is_empty() => {
                for file in &given {
                    self.forget_given(id, &file.attachment.id);
                }
                self.add_files(id, given.into_iter())?;
                call(carried)
            }
            answered => answered,
        }
    }

    fn add_files<'a>(&self, id: &SessionId, files: impl Iterator<Item = &'a FileToSend>) -> Result<(), ClientError> {
        for file in files {
            let FileToSend { attachment, data } = file;
            file.give(|kind| self.attachment_add(id, &attachment.id, &attachment.name, kind, data.clone()))?;
        }
        Ok(())
    }
}
