use std::sync::Arc;
use std::time::Instant;

use protocol::attachment::Attachment;
use protocol::client::Request;
use protocol::client::hub::HubStatus;
use protocol::client::switches::{SetOutcome, Switch, Switches};
use protocol::client::updates::UpdateOutcome;
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{AttachmentId, CommitId, DeviceId, QueuedPrompt, Session, SessionId, TerminalId, WorkspaceId};

use super::Kept;
use crate::{
    Commands, Connection, Drafts, FilesFor, LiveLog, OpenFile, OpenSession, OpenTerminal, ReadBack, RecordsFeed, Reply,
    Result, View,
};

/// The hub a view shows, whichever connection its [`Link`](crate::link::Link) has. Each clone is the same hub. What
/// it opens is followed on each connection from now on, until every clone of what that returns has gone.
#[derive(Clone)]
pub struct Hub {
    kept: Arc<Kept>,
}

impl Hub {
    /// Read or follow the hub's process details and activity. A reconnect needs a fresh read.
    pub fn status(&self) -> rrpc::Result<rrpc::Read<HubStatus, HubStatus>> {
        self.ready().map_err(|_| rrpc::Error::Disconnected)?.status()
    }

    /// A one-time reading, also available on a connection with only the control stream.
    pub fn read_status(&self) -> Reply<protocol::client::HubStatus> {
        self.start_read(Connection::hub_status)
    }

    pub fn watch_projects(&self) -> crate::ProjectWatch {
        self.kept.watch_projects()
    }

    pub fn watch_providers(&self) -> crate::ListWatch<protocol::client::providers::Configurations> {
        self.kept.watch_providers()
    }

    pub fn watch_updates(&self) -> crate::ListWatch<protocol::client::updates::UpdateStatus> {
        self.kept.watch_updates()
    }

    pub fn watch_switches(&self) -> crate::ListWatch<Switches> {
        self.kept.watch_switches()
    }

    pub fn watch_limits(&self) -> crate::ListWatch<protocol::client::account_limits::Heard> {
        self.kept.watch_limits()
    }

    pub fn watch_catalog(&self) -> crate::ListWatch<protocol::client::agent_catalog::Catalog> {
        self.kept.watch_catalog()
    }

    /// Re-opens a failed or stale `AgentCatalog.current` subscription on the current connection.
    pub fn retry_catalog(&self) {
        self.kept.retry_catalog();
    }

    /// Settings can only offer an edit on the connection that supplied a fresh reading.
    pub fn switches(&self, watch: &crate::ListWatch<Switches>) -> Option<(Option<Round>, Switches)> {
        let (round, ready) = self.kept.connection_round();
        let edit = ready.as_ref().filter(|c| !c.is_disconnected()).map(|_| Round(round));
        let reading = watch.current().ok()??;
        Some((edit.filter(|_| reading.fresh), *reading.value))
    }

    pub fn set_switch(&self, round: Round, setting: Switch, on: bool) -> Option<Reply<SetOutcome>> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        let connection = self.on_round(round)?;
        Some(connection.start(move |c| c.set_switch_until(setting, on, deadline)))
    }

    pub(crate) fn of(kept: Arc<Kept>) -> Hub {
        Hub { kept }
    }

    /// Available once a connection starts the records feed. A different protocol needs its own baseline.
    pub fn records(&self) -> Option<RecordsFeed> {
        self.kept.records()
    }

    /// Whether two views follow the same hub, even across a reconnect.
    pub fn same_hub(&self, other: &Hub) -> bool {
        Arc::ptr_eq(&self.kept, &other.kept)
    }

    pub fn watch_requests(&self) -> crate::diagnostics::Requests {
        self.kept.lasting().recorder.watch()
    }

    /// A generation and its counters must come from the same connection.
    pub fn network(&self) -> crate::diagnostics::ConnectionReading {
        let (round, connection) = self.kept.connection_round();
        crate::diagnostics::ConnectionReading {
            round,
            connected: connection.is_some(),
            network: connection.and_then(|connection| connection.network()),
        }
    }

    /// Whether a connection has caught up on the hub's records, which is the only one [`Hub::ask`] sends on.
    pub fn caught_up(&self) -> bool {
        self.kept.ready().is_some()
    }

    /// Changes each time a new connection catches up, so a view that keeps what it asked on one, such as what a chat's
    /// agent offers, knows to let it go.
    pub fn round(&self) -> Round {
        Round(self.kept.round())
    }

    /// Returns at once. It's sent only on a connection that has caught up, so nothing acts on records the first list on
    /// a new one is about to replace, and before that fails with [`rrpc::Error::Disconnected`]. Once sent, it runs to
    /// the end whatever the caller does, and the record its reply carries is in the records when the reply comes.
    pub fn ask<R>(&self, request: R) -> Reply<R::Reply>
    where
        R: Request + Send + 'static,
        R::Reply: Send + 'static,
    {
        match self.ready() {
            Ok(connection) => connection.start(move |connection| connection.call(request)),
            Err(e) => Reply::now(Err(e)),
        }
    }

    /// Never send an update meant for a previous connection on its replacement.
    pub fn update_hub(&self, round: Round) -> Option<Reply<UpdateOutcome>> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        Some(self.on_round(round)?.start(move |connection| connection.update_hub_until(deadline)))
    }

    fn on_round(&self, round: Round) -> Option<Connection> {
        let (current, connection) = self.connection_round();
        connection.filter(|_| current == round)
    }

    /// Read the round and its ready connection together, even during a reconnect.
    pub fn connection_round(&self) -> (Round, Option<Connection>) {
        let (round, connection) = self.kept.connection_round();
        (Round(round), connection)
    }

    /// Asks as [`Hub::ask`] does, once everything typed so far has been kept, such as for a comment saved from what's
    /// typed of it. Fails with [`rrpc::Error::Disconnected`] if the connection goes while it waits.
    pub fn ask_once_kept<R>(&self, request: R) -> Reply<R::Reply>
    where
        R: Request + Send + 'static,
        R::Reply: Send + 'static,
    {
        let kept = self.kept.drafts().flushed();
        let hub = Arc::clone(&self.kept);
        self.start(move |connection| {
            // An answer, whether it's kept or as far as it could get, so a hub that's gone can't hold this forever.
            Kept::wait_for_kept(&hub, &kept);
            connection.call(request)
        })
    }

    // Remove this wrapper with `Connection::start` (#4290). For new edits, enqueue directly as `rename_workspace` does.
    /// Starts a blocking call on the ready connection or returns [`rrpc::Error::Disconnected`].
    pub(crate) fn start<T: Send + 'static>(
        &self,
        call: impl FnOnce(&Connection) -> Result<T> + Send + 'static,
    ) -> Reply<T> {
        match self.ready() {
            Ok(connection) => connection.start(call),
            Err(e) => Reply::now(Err(e)),
        }
    }

    /// Tracks [`Connection::start`] calls across this hub's connections. Use [`Self::drain_commands`] for
    /// rRPC commands on the active connection.
    pub fn commands(&self) -> Commands {
        self.kept.lasting().commands()
    }

    /// Reads started with `start_read` on every connection, so tests can establish a causal boundary after releasing
    /// a held read without sleeping.
    #[cfg(any(test, feature = "testing"))]
    pub fn reads(&self) -> Commands {
        self.kept.lasting().reads()
    }

    /// How many queued callers are currently blocked waiting for their turn in `session_id`'s prompt line.
    #[cfg(any(test, feature = "testing"))]
    pub fn line_waiters(&self, session_id: &SessionId) -> usize {
        self.kept.lasting().line_waiters(session_id)
    }

    /// Captures outgoing rRPC commands already admitted on the active connection, skipping
    /// connection-only reports such as activity. Completion means each attempt ended, not
    /// that the hub applied it.
    pub fn drain_commands(&self) -> Option<crate::Work> {
        self.kept.drain_commands()
    }

    /// Whether a prompt to send or queue in the chat, or the end of conversation mode, hasn't been answered yet,
    /// whichever connection it went on.
    pub fn is_sending(&self, session_id: &SessionId) -> bool {
        self.kept.lasting().is_sending(session_id)
    }

    /// A place in the chat's line of prompts, after every one written so far, whichever connection each goes on.
    pub(crate) fn line_up(&self, session_id: &SessionId) -> crate::client::Place {
        self.kept.lasting().line_up(session_id)
    }

    /// What's being queued from here for `session` that isn't on its record yet, oldest first.
    pub fn queueing(&self, session: &Session) -> Vec<QueuedPrompt> {
        self.kept.lasting().queueing(session)
    }

    pub fn comment_ranges(&self) -> bool {
        self.ready().is_ok_and(|connection| connection.comment_ranges())
    }

    /// As the newest connection's hello said, empty before there's been one.
    pub fn hub_version(&self) -> String {
        self.kept.hub_version()
    }

    /// Kept on whichever connection there is, caught up or not, so nothing typed waits for a new one to catch up.
    pub fn drafts(&self) -> Drafts {
        self.kept.drafts().clone()
    }

    /// Without a connection that has caught up, each read says it was cut off, so they're read again on the next
    /// connection.
    pub fn read_back(&self, kept_for: &FilesFor, files: Vec<Attachment>) -> ReadBack {
        match self.ready() {
            Ok(connection) => connection.read_back(kept_for, files),
            Err(_) => ReadBack::cut_off(files),
        }
    }

    /// The device the hub takes this client to be on, as the newest connection said. `None` before there's been one,
    /// or for a client on no device.
    pub fn device(&self) -> Option<DeviceId> {
        self.kept.device()
    }

    /// Whether someone could be working in this client, said on each connection from now on, since a hub that updates
    /// itself waits until nobody is. A client is in use until it says otherwise.
    pub fn set_in_use(&self, in_use: bool) {
        drop(self.kept.in_use().set(in_use));
    }

    /// Hears each time a new connection catches up, while it's held.
    pub fn rounds(&self) -> flume::Receiver<()> {
        self.kept.rounds()
    }

    /// Whether the hub is on this machine, as the newest connection said, even once it's gone, since where a hub is
    /// doesn't change with its connection. False before there's been one.
    pub fn on_this_machine(&self) -> bool {
        self.kept.on_this_machine()
    }

    pub fn open_file(&self, id: &WorkspaceId, commit: &CommitId, path: &str) -> OpenFile {
        OpenFile::start(self, id, commit, path)
    }

    /// Waits on the caller's thread, for one that can, such as one reading a video a part at a time. It's sent only as
    /// [`Hub::ask`] says.
    pub fn call<R: Request>(&self, request: R) -> Result<R::Reply> {
        self.ready()?.call(request)
    }

    /// Waits as [`Hub::call`] does.
    pub fn read_attachment(&self, session_id: &SessionId, id: &AttachmentId) -> Result<Vec<u8>> {
        self.ready()?.attachment_read(session_id, id)
    }

    pub(crate) fn ready(&self) -> Result<Connection> {
        self.kept.ready().ok_or_else(|| rrpc::Error::Disconnected.into())
    }

    /// What's asked through it is sent as [`Hub::ask`] says.
    pub fn open_transcript(&self, session: &Session, view: View) -> OpenSession {
        let records = self.kept.feed();
        self.kept.open(|connection| OpenSession::start(self, connection, records, session, view), OpenSession::carried)
    }

    /// Follows `session`'s events from the one after its last.
    pub fn open_live_log(&self, session: &Session) -> LiveLog {
        self.kept.open(|connection| LiveLog::start(connection, session), LiveLog::carried)
    }

    pub fn open_terminal(&self, id: &TerminalId) -> OpenTerminal {
        self.kept.open(|connection| OpenTerminal::start(connection, id), OpenTerminal::carried)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Round(u64);

#[cfg(any(test, feature = "testing"))]
impl Hub {
    /// Taken to have caught up at once, for a stand-in hub that doesn't send its records, which a link would wait for.
    pub fn caught_up_on(connection: &Connection) -> Hub {
        let hub = Hub { kept: Arc::new(Kept::new()) };
        hub.kept.connected(connection);
        hub.kept.set_ready(Some(connection.clone()));
        hub
    }
}

#[cfg(any(test, feature = "testing"))]
impl Hub {
    /// Holds the link's thread back from what it's next asked, such as to connect again, until what this returns goes.
    pub fn hold_the_link(&self) -> LinkHeld {
        *self.kept.asks_held.0.lock() = true;
        LinkHeld(Arc::clone(&self.kept))
    }
}

#[cfg(any(test, feature = "testing"))]
pub struct LinkHeld(Arc<Kept>);

#[cfg(any(test, feature = "testing"))]
impl Drop for LinkHeld {
    fn drop(&mut self) {
        let (held, let_go) = &self.0.asks_held;
        *held.lock() = false;
        let_go.notify_all();
    }
}

#[cfg(any(test, feature = "testing"))]
impl Hub {
    /// Gives tests the reply to a change, so they can tell when each report in a burst has finished.
    pub fn report_in_use(&self, in_use: bool) -> Option<Reply<()>> {
        self.kept.in_use().set(in_use)
    }

    /// Carries on to `connection` as a link does to a new one, taking it to have caught up at once.
    pub fn carry_on_to(&self, connection: &Connection) {
        self.kept.set_ready(None);
        self.kept.connected(connection);
        self.kept.set_ready(Some(connection.clone()));
    }
}

#[cfg(test)]
impl Hub {
    pub(crate) fn alone(&self) -> bool {
        Arc::strong_count(&self.kept) == 1
    }

    pub(crate) fn waiting_on_kept(&self) -> usize {
        self.kept.waiting_on_kept()
    }

    pub(crate) fn in_use_waiting(&self) -> usize {
        self.kept.in_use().waiting_to_send()
    }

    pub(crate) fn in_use_in_flight(&self) -> usize {
        self.kept.in_use().in_flight()
    }
}
