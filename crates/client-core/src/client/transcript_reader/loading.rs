use std::sync::Arc;

use parking_lot::Mutex;
use protocol::client::reader::{Document, Part};
use protocol::client::window::Window;
use protocol::model::{ChatId, ClientMessageId, Place, QueuedPrompt, Seq, SubagentId};

use super::super::follow::{Carried, FollowError, Following};
use super::super::{Connection, RecordsFeed};
use super::reader::{Choice, Reader};
use super::source::TranscriptSource;
use crate::Hub;
use crate::transcript_log::{Changes, ChatRetry, TranscriptLog};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// The agent's own events.
    Own,
    Subagent(SubagentId),
}

impl View {
    fn into_child(self) -> Option<SubagentId> {
        match self {
            View::Subagent(subagent) => Some(subagent),
            View::Own => None,
        }
    }
}

/// Kept current until every clone has gone, and carried on to each new connection its [`Hub`] makes.
#[derive(Clone)]
pub struct TranscriptReader {
    pub(super) follow: Following<Arc<TranscriptLog>>,
    pub(crate) hub: Hub,
    document: Document,
    choice: Arc<Mutex<Choice>>,
}

/// The requested window and the latest rows, without a live reader.
pub struct TranscriptBookmark {
    hub: Hub,
    document: Document,
    window: Window,
    log: Arc<TranscriptLog>,
}

impl TranscriptBookmark {
    pub fn document(&self) -> Document {
        self.document.clone()
    }

    pub fn requested(&self) -> Window {
        self.window
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn version(&self) -> Arc<TranscriptLog> {
        self.log.clone()
    }

    pub fn resume(&self) -> TranscriptReader {
        self.hub.resume_transcript(self)
    }
}

impl TranscriptReader {
    /// Drop the reader after bookmarking it. Deliveries on that reader cannot mutate the saved version.
    pub fn bookmark(&self) -> TranscriptBookmark {
        TranscriptBookmark {
            hub: self.hub.clone(),
            document: self.document(),
            window: self.requested(),
            log: self.version(),
        }
    }

    pub(crate) fn resume(
        bookmark: &TranscriptBookmark,
        connection: Option<&Connection>,
        records: &RecordsFeed,
    ) -> Self {
        let mut log = bookmark.log.clone();
        if log.retry.is_some() {
            Arc::make_mut(&mut log).retry = None;
        }
        Self::follow(&bookmark.hub, connection, records, bookmark.document.clone(), bookmark.window, log)
    }

    /// `records` holds the chat's own records until every clone of this has gone.
    pub(crate) fn start(
        hub: &Hub,
        connection: Option<&Connection>,
        records: &RecordsFeed,
        chat: &ChatId,
        view: View,
    ) -> TranscriptReader {
        // It doesn't know how far it goes until the hub says.
        let log = TranscriptLog::new(Place::default());
        let document = Document { chat: chat.clone(), child: view.into_child() };
        Self::follow(hub, connection, records, document, Window::default(), Arc::new(log))
    }

    fn follow(
        hub: &Hub,
        connection: Option<&Connection>,
        records: &RecordsFeed,
        document: Document,
        window: Window,
        log: Arc<TranscriptLog>,
    ) -> Self {
        let choice = Arc::new(Mutex::new(Choice::at(window)));
        let pending = Following::unstarted(log);
        let reader = Reader::new(document.clone(), Arc::clone(&choice), pending.wake_handle());
        let source = TranscriptSource::new(reader, records.reach(), hub.client());
        let delays = hub.chat_retry_delays();
        let follow = pending.start_thread(connection, move |connection, shared, woken| {
            source.run(connection, &shared, &woken, delays);
        });
        TranscriptReader { follow, hub: hub.clone(), document, choice }
    }

    /// Retry only the reads for this chat. A second click while reconnecting does nothing.
    pub fn retry(&self) {
        let requested = self.follow.quietly(|log| {
            if log.retry != Some(ChatRetry::Available) {
                return false;
            }
            Arc::make_mut(log).retry = Some(ChatRetry::Reconnecting);
            true
        });
        if requested {
            self.follow.teller().tell();
            self.follow.wake();
        }
    }

    pub fn document(&self) -> Document {
        self.document.clone()
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
    }

    pub fn requested(&self) -> Window {
        self.choice.lock().window
    }

    /// The old rows stay visible until the replacement arrives.
    pub fn move_window(&self, window: Window) {
        if self.choice.lock().request(window) {
            self.follow.wake();
        }
    }

    /// A read may finish after the item changed or left the window.
    pub fn restore(&self, part: &Part, text: String) -> bool {
        if part.document != self.document {
            return false;
        }
        let restored = self.follow.quietly(|log| Arc::make_mut(log).restore(part, text));
        if restored {
            self.follow.teller().tell();
        }
        restored
    }

    /// It holds one signal at a time, so a slow view never falls behind. Each signal goes to one receiver, so one view
    /// listens.
    pub fn changed(&self) -> &flume::Receiver<()> {
        &self.follow.changed
    }

    /// Never changes, since what comes next goes in the next version. A reader reads the same log however much comes
    /// meanwhile, and keeps nothing waiting while it does.
    pub fn version(&self) -> Arc<TranscriptLog> {
        self.follow.read(Arc::clone)
    }

    pub fn read<T>(&self, read: impl FnOnce(&TranscriptLog) -> T) -> T {
        read(&self.version())
    }

    /// Taken together, so what changed is what makes this version from the last one caught up with.
    pub fn catch_up(&self) -> (Arc<TranscriptLog>, Changes) {
        self.follow.quietly(|log| {
            let changes = Arc::make_mut(log).take_changes();
            (Arc::clone(log), changes)
        })
    }

    /// Whether all it follows has arrived: the window, the outline and the chat's own records.
    #[cfg(any(test, feature = "testing"))]
    pub fn caught_up(&self) -> bool {
        self.follow.connected()
    }

    pub(crate) fn add_pending(&self, prompt: QueuedPrompt) {
        self.follow.update(|log| Arc::make_mut(log).add_pending(prompt));
    }

    pub(crate) fn recorded_at(&self, id: &ClientMessageId, seq: Seq) {
        self.follow.update(|log| Arc::make_mut(log).recorded_at(id, seq));
    }

    pub(crate) fn remove_pending(&self, client_msg_id: &ClientMessageId) -> Option<QueuedPrompt> {
        self.follow.update(|log| Arc::make_mut(log).remove_pending(client_msg_id))
    }

    pub(crate) fn chat_id(&self) -> &ChatId {
        &self.document.chat
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }

    pub fn take_errors(&self) -> Vec<FollowError> {
        self.follow.take_errors()
    }
}
