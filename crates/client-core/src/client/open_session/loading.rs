use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::reader::{Document, Part};
use protocol::client::window::Window;
use protocol::model::{ClientMessageId, Place, QueuedPrompt, Seq, Session, SessionId, SubagentId};

use super::super::follow::{Carried, FollowError, Following};
use super::super::{Connection, RecordsFeed};
use super::reader::{Choice, Reader};
use super::source::SessionSource;
use crate::Hub;
use crate::session_log::{Changes, ChatRetry, RecordedApprovals, SessionLog};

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
pub struct OpenSession {
    pub(super) follow: Following<Arc<SessionLog>>,
    pub(crate) hub: Hub,
    document: Document,
    choice: Arc<Mutex<Choice>>,
}

impl OpenSession {
    /// `records` holds the session's own records until every clone of this has gone.
    pub(crate) fn start(
        hub: &Hub,
        connection: Option<&Connection>,
        records: &RecordsFeed,
        session: &Session,
        view: View,
    ) -> OpenSession {
        Self::with_retries(hub, connection, records, session, view, [1, 2, 4].map(Duration::from_secs))
    }

    pub(super) fn with_retries(
        hub: &Hub,
        connection: Option<&Connection>,
        records: &RecordsFeed,
        session: &Session,
        view: View,
        delays: [Duration; 3],
    ) -> OpenSession {
        // It doesn't know how far it goes until the hub says.
        let mut log = SessionLog::new(Place::default());
        // What waits is asked about wherever it was asked, from the start. A subagent's view asks nothing.
        if !matches!(view, View::Subagent(_)) {
            log.waiting_on(&RecordedApprovals::of(session));
        }
        let document = Document { chat: session.id.clone(), child: view.into_child() };
        let choice = Arc::default();
        let pending = Following::unstarted(Arc::new(log));
        let reader = Reader::new(document.clone(), Arc::clone(&choice), pending.wake_handle());
        let source = SessionSource::new(reader, records.reach());
        let follow = pending.start_thread(connection, move |connection, shared, woken| {
            source.run(connection, &shared, &woken, delays);
        });
        OpenSession { follow, hub: hub.clone(), document, choice }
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
    pub fn version(&self) -> Arc<SessionLog> {
        self.follow.read(Arc::clone)
    }

    pub fn read<T>(&self, read: impl FnOnce(&SessionLog) -> T) -> T {
        read(&self.version())
    }

    /// Taken together, so what changed is what makes this version from the last one caught up with.
    pub fn catch_up(&self) -> (Arc<SessionLog>, Changes) {
        self.follow.quietly(|log| {
            let changes = Arc::make_mut(log).take_changes();
            (Arc::clone(log), changes)
        })
    }

    /// Fetches each request `recorded` says is waiting that isn't loaded.
    pub fn waiting_on(&self, recorded: &RecordedApprovals) {
        self.follow.quietly(|log| Arc::make_mut(log).waiting_on(recorded));
        self.follow.wake();
    }

    /// Whether all it follows has arrived: the window, the outline and the session's own records.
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

    pub(crate) fn session_id(&self) -> &SessionId {
        &self.document.chat
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }

    pub fn take_errors(&self) -> Vec<FollowError> {
        self.follow.take_errors()
    }
}
