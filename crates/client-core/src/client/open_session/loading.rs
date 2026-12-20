use std::ops::Range;
use std::sync::Arc;

use protocol::find::Needle;
use protocol::model::{ClientMessageId, Place, QueuedPrompt, Session, SessionId, SubagentId};
use search::{Search, Searched, Searches};

use super::super::follow::{Carried, FollowError, Following};
use super::super::{Connection, RecordsFeed};
use super::search;
use super::source::SessionSource;
use crate::Hub;
use crate::session_log::{Changes, RecordedApprovals, SessionLog};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    /// The agent's own events.
    Own,
    Subagent(SubagentId),
}

impl View {
    pub(super) fn subagent(&self) -> Option<&SubagentId> {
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
    pub(super) session_id: SessionId,
    pub(super) view: View,
    pub(super) searches: Arc<Searches>,
}

impl OpenSession {
    /// Subscribe before reading the outline so every later change reaches the same log.
    /// `records` holds the session's own records until every clone of this has gone.
    pub(crate) fn start(
        hub: &Hub,
        connection: Option<&Connection>,
        records: &RecordsFeed,
        session: &Session,
        view: View,
    ) -> OpenSession {
        // It doesn't know how far it goes until the hub says.
        let mut log = SessionLog::new(Place::default());
        // What waits is asked about wherever it was asked, from the start. A subagent's view asks nothing.
        if !matches!(view, View::Subagent(_)) {
            log.waiting_on(&RecordedApprovals::of(session));
        }
        let source = SessionSource {
            session_id: session.id.clone(),
            view: view.clone(),
            placed: false,
            read_from: connection.map(|connection| connection.hub_version().to_string()),
            records: records.reach(),
        };
        source.records.change(|records| {
            records.want_session(&session.id);
            false
        });
        let follow = Following::start(connection, Arc::new(log), move || source);
        follow.wake();
        OpenSession { follow, hub: hub.clone(), session_id: session.id.clone(), view, searches: Arc::default() }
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

    /// `unfetched` is the lowest row the frame couldn't draw, which is fetched around. Without it, only pages a hub
    /// update made stale are fetched. Called even when every row is loaded, so a later fetch or live event can't evict
    /// something still on screen.
    pub fn want(&self, rows: Range<usize>, unfetched: Option<usize>) {
        let (evicted, fetch) = self.follow.quietly(|log| {
            let evicted = !log.focused_on(&rows, unfetched) && Arc::make_mut(log).focus_on(rows, unfetched);
            (evicted, log.wants_pages())
        });
        if evicted {
            self.follow.teller().tell();
        }
        if fetch {
            self.follow.wake();
        }
    }

    /// Fetches each request `recorded` says is waiting that isn't loaded.
    pub fn waiting_on(&self, recorded: &RecordedApprovals) {
        self.follow.quietly(|log| Arc::make_mut(log).waiting_on(recorded));
        self.follow.wake();
    }

    pub(crate) fn add_pending(&self, prompt: QueuedPrompt) {
        self.follow.update(|log| Arc::make_mut(log).add_pending(prompt));
    }

    pub(crate) fn remove_pending(&self, client_msg_id: &ClientMessageId) -> Option<QueuedPrompt> {
        self.follow.update(|log| Arc::make_mut(log).remove_pending(client_msg_id))
    }

    pub(crate) fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub(crate) fn carried(&self) -> Box<dyn Carried> {
        Box::new(self.follow.giver())
    }

    /// Looks through the events the log doesn't hold, on a background thread. Those it holds, and those it's given from
    /// now on, a view looks through itself. Each event found is read with what's within `around` places of it.
    pub fn search(&self, needle: Needle, around: usize) -> Search {
        self.search_with(needle, around, None)
    }

    /// Labels and times formatted by the client aren't present in the stored text. Read the missing rows
    /// in bounded stretches so the view can check those fields alongside the ordinary matches.
    pub fn search_rendered(&self, needle: Needle, around: usize, log: &SessionLog) -> Search {
        let mut missing = Vec::new();
        let mut start = 0;
        for loaded in log.loaded_rows() {
            if start < loaded.start {
                missing.push(start..loaded.start);
            }
            start = loaded.end;
        }
        if start < log.row_count() {
            missing.push(start..log.row_count());
        }
        self.search_with(needle, around, Some(missing))
    }

    fn search_with(&self, needle: Needle, around: usize, missing: Option<Vec<Range<usize>>>) -> Search {
        if missing.as_ref().map_or_else(|| self.follow.read(|log| log.holds_every_event()), Vec::is_empty) {
            return Search::finished(Searched::Done);
        }
        if needle.query().trim().chars().count() < Search::SHORTEST {
            return Search::finished(Searched::TooShort);
        }
        let asking =
            search::Asking { session_id: self.session_id.clone(), view: self.view.clone(), needle, around, missing };
        match self.hub.ready() {
            Ok(connection) => search::Job::start(&connection, asking, &self.searches, self.follow.teller()),
            Err(e) => {
                // As a search that fails on its thread says so, so a view hears of it.
                self.follow.teller().tell();
                Search::failed(e)
            }
        }
    }

    pub fn take_errors(&self) -> Vec<FollowError> {
        self.follow.take_errors()
    }
}
