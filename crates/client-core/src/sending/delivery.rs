use protocol::client::agent::PromptSent;
use protocol::model::{AttachmentId, ClientMessageId, QueueIntent, QueuedPrompt, Session, SessionId};
use protocol::prompt::{Prompt, PromptFrom};

use crate::Hub;
use crate::attachments::FileToSend;
use crate::client::{ClientError, Connection, OpenSession, Place, Reply, Result, Shown, new_message_id};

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
    pub error: ClientError,
    pub prompt: Prompt<FileToSend>,
}

pub struct Taking<T> {
    pub(super) reply: Reply<std::result::Result<T, NotTaken>>,
    /// What was said, kept for when the call never ran and took its files with it.
    pub(super) said: Prompt<FileToSend>,
    pub(super) _shown: Option<Shown>,
}

impl<T> Taking<T> {
    pub async fn recv(self) -> std::result::Result<T, NotTaken> {
        match self.reply.recv().await {
            Ok(taken) => taken,
            // Only a call that never ran ends here, and its files went with it.
            Err(error) => Err(NotTaken { error, prompt: self.said }),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn wait(self) -> std::result::Result<T, NotTaken> {
        match self.reply.wait() {
            Ok(taken) => taken,
            Err(error) => Err(NotTaken { error, prompt: self.said }),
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
    /// Says whether the call ended recorded. Until then it's taken for not recorded, as a call that never ran is.
    pub(super) fn ended(&mut self, recorded: bool) {
        self.recorded = recorded;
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
    /// Starts sending a prompt on the connection that has caught up, as [`crate::Hub::ask`] says, or hands it back at
    /// once without one. The chat shows it as [`crate::SessionLog::pending`] until the hub records it or it's handed
    /// back.
    pub fn start_sending(&self, written: Written) -> Taking<PromptSent> {
        let connection = match self.hub.ready() {
            Ok(connection) => connection,
            Err(error) => {
                let said = written.prompt.carrying_too(Vec::new());
                let reply = Reply::now(Ok(Err(NotTaken { error, prompt: written.prompt })));
                return Taking { reply, said, _shown: None };
            }
        };
        self.add_pending(written.on_its_way());
        let client_msg_id = written.client_msg_id.clone();
        let mut on_its_way = OnItsWay { shown_in: self.clone(), client_msg_id, recorded: false };
        connection.start_in_line(self.session_id(), written, move |connection, place, id, written| {
            let sent = connection.send_in_line(place, id, written);
            on_its_way.ended(matches!(sent, Ok(PromptSent::Recorded { .. })));
            sent
        })
    }
}

impl Hub {
    /// Starts queueing a prompt on the connection that has caught up, as [`Hub::ask`] says, or hands it back at once
    /// without one.
    pub fn start_queueing(&self, id: &SessionId, written: Written) -> Taking<Session> {
        match self.ready() {
            Ok(connection) => connection.start_queueing(id, written),
            Err(error) => {
                let said = written.prompt.carrying_too(Vec::new());
                let reply = Reply::now(Ok(Err(NotTaken { error, prompt: written.prompt })));
                Taking { reply, said, _shown: None }
            }
        }
    }
}

impl Connection {
    /// [`Connection::queueing`] shows it until its reply is received, or the [`Taking`] let go of.
    pub fn start_queueing(&self, id: &SessionId, written: Written) -> Taking<Session> {
        let shown = self.show_queueing(id, written.on_its_way());
        Taking { _shown: Some(shown), ..self.start_in_line(id, written, Connection::queue_in_line) }
    }

    /// A hub refuses a prompt naming a file it hasn't got, so the files go first, in order. The prompt is only
    /// borrowed, so a caller can offer it again if this fails, and its IDs mean nothing is recorded or added twice.
    pub fn send_prompt(&self, id: &SessionId, written: &Written) -> Result<PromptSent> {
        self.send_in_line(&self.line_up(id), id, written)
    }

    pub(super) fn start_in_line<T: Send + 'static>(
        &self,
        id: &SessionId,
        written: Written,
        call: impl FnOnce(&Connection, &Place, &SessionId, &Written) -> Result<T> + Send + 'static,
    ) -> Taking<T> {
        let place = self.line_up(id);
        let (id, said) = (id.clone(), written.prompt.carrying_too(Vec::new()));
        let reply = self.start(move |connection| {
            let taken = call(connection, &place, &id, &written);
            Ok(taken.map_err(|error| NotTaken { error, prompt: written.prompt }))
        });
        Taking { reply, said, _shown: None }
    }

    pub(super) fn send_in_line(&self, place: &Place, id: &SessionId, written: &Written) -> Result<PromptSent> {
        let client_msg_id = &written.client_msg_id;
        self.carrying(place, id, &written.prompt, |carried| self.send_carried(id, client_msg_id.clone(), carried))
    }

    pub(super) fn queue_in_line(&self, place: &Place, id: &SessionId, written: &Written) -> Result<Session> {
        let client_msg_id = &written.client_msg_id;
        self.carrying(place, id, &written.prompt, |carried| self.queue_carried(id, client_msg_id.clone(), carried))
    }

    /// A file this connection already gave the hub, such as one kept with a draft, isn't sent again. If the hub says
    /// one isn't there after all, each is added and the call made once more, which can't record it twice, since the
    /// hub refuses before it records anything.
    pub(super) fn carrying<T>(
        &self,
        place: &Place,
        id: &SessionId,
        prompt: &Prompt<FileToSend>,
        call: impl Fn(Prompt<AttachmentId>) -> Result<T>,
    ) -> Result<T> {
        prompt.check().map_err(protocol::client::ApiError::from)?;
        let files = &prompt.files;
        let given: Vec<&FileToSend> = files.iter().filter(|file| self.has_given(id, &file.attachment.id)).collect();
        self.add_files(id, files.iter().filter(|file| !self.has_given(id, &file.attachment.id)))?;
        let carried = prompt.carrying_too(files.iter().map(|file| file.attachment.id.clone()).collect());
        place.wait_turn();
        match call(carried.clone()) {
            Err(e) if e.is_not_found() && !given.is_empty() => {
                for file in &given {
                    self.forget_given(id, &file.attachment.id);
                }
                self.add_files(id, given.into_iter())?;
                call(carried)
            }
            answered => answered,
        }
    }

    pub(super) fn add_files<'a>(&self, id: &SessionId, files: impl Iterator<Item = &'a FileToSend>) -> Result<()> {
        for file in files {
            let FileToSend { attachment, data } = file;
            file.give(|kind| self.attachment_add(id, &attachment.id, &attachment.name, kind, data.clone()))?;
        }
        Ok(())
    }
}
