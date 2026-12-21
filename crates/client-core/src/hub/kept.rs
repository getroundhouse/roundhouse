#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use parking_lot::Mutex;
use protocol::client::account_limits::Heard;
use protocol::client::agent_catalog::Catalog;
use protocol::client::projects::ProjectList;
use protocol::client::providers::Configurations;
use protocol::client::switches::Switches;
use protocol::client::updates::UpdateStatus;
use protocol::model::DeviceId;

use super::in_use::InUse;
use crate::client::{Carried, Lasting, Views};
use crate::{Connection, Drafts, RecordsFeed};

pub(crate) struct Kept {
    /// Started with the link, so what's opened before there's a connection has records to take its own into.
    feed: RecordsFeed,
    drafts: Drafts,
    lasting: Lasting,
    hub_version: Mutex<String>,
    device: Mutex<Option<DeviceId>>,
    rounds: Mutex<Vec<flume::Sender<()>>>,
    uses_records_feed: AtomicBool,
    on_this_machine: AtomicBool,
    ready: Mutex<Option<Connection>>,
    round: AtomicU64,
    opened: Mutex<Opened>,
    in_use: InUse,
    #[cfg(test)]
    waiting_for_drafts: AtomicUsize,
    #[cfg(any(test, feature = "testing"))]
    pub(super) asks_held: (Mutex<bool>, parking_lot::Condvar),
}

#[derive(Default)]
struct Opened {
    /// Caught up or not, since what's followed starts again from where it stands on it.
    connection: Option<Connection>,
    projects: Views<ProjectList>,
    providers: Views<Configurations>,
    updates: Views<UpdateStatus>,
    switches: Views<Switches>,
    catalog: Views<Catalog>,
    limits: Views<Heard>,
    each: Vec<Box<dyn Carried>>,
}

impl Opened {
    /// A refused dial cannot leave any list showing data from an earlier connection.
    fn reconnect_lists(&self, connection: Option<&Connection>) {
        self.projects.reconnect(connection);
        self.providers.reconnect(connection);
        self.updates.reconnect(connection);
        self.switches.reconnect(connection);
        self.catalog.reconnect(connection);
        self.limits.reconnect(connection);
    }
}

impl Kept {
    pub(crate) fn new() -> Kept {
        Kept {
            feed: RecordsFeed::started(None),
            drafts: Drafts::started(None),
            lasting: Lasting::default(),
            hub_version: Mutex::new(String::new()),
            device: Mutex::new(None),
            rounds: Mutex::default(),
            uses_records_feed: AtomicBool::new(false),
            on_this_machine: AtomicBool::new(false),
            ready: Mutex::new(None),
            round: AtomicU64::new(0),
            opened: Mutex::default(),
            in_use: InUse::new(),
            #[cfg(test)]
            waiting_for_drafts: AtomicUsize::new(0),
            #[cfg(any(test, feature = "testing"))]
            asks_held: (Mutex::new(false), parking_lot::Condvar::new()),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn until_asks_let_go(&self) {
        let (held, let_go) = &self.asks_held;
        let mut held = held.lock();
        while *held {
            let_go.wait(&mut held);
        }
    }

    pub(crate) fn records(&self) -> Option<RecordsFeed> {
        self.uses_records_feed.load(Ordering::SeqCst).then(|| self.feed.clone())
    }

    /// Whether or not there's been a connection.
    pub(crate) fn feed(&self) -> &RecordsFeed {
        &self.feed
    }

    pub(crate) fn on_this_machine(&self) -> bool {
        self.on_this_machine.load(Ordering::SeqCst)
    }

    pub(crate) fn lasting(&self) -> &Lasting {
        &self.lasting
    }

    pub(crate) fn hub_version(&self) -> String {
        self.hub_version.lock().clone()
    }

    pub(crate) fn drafts(&self) -> &Drafts {
        &self.drafts
    }

    pub(crate) fn device(&self) -> Option<DeviceId> {
        self.device.lock().clone()
    }

    pub(crate) fn in_use(&self) -> &InUse {
        &self.in_use
    }

    #[cfg(test)]
    pub(super) fn waiting_on_kept(&self) -> usize {
        self.waiting_for_drafts.load(Ordering::SeqCst)
    }

    #[cfg(test)]
    pub(super) fn wait_for_kept(hub: &Self, kept: &flume::Receiver<()>) {
        hub.waiting_for_drafts.fetch_add(1, Ordering::SeqCst);
        let _ = kept.recv();
        hub.waiting_for_drafts.fetch_sub(1, Ordering::SeqCst);
    }

    #[cfg(not(test))]
    pub(super) fn wait_for_kept(_hub: &Self, kept: &flume::Receiver<()>) {
        let _ = kept.recv();
    }

    pub(crate) fn rounds(&self) -> flume::Receiver<()> {
        let (tell, told) = flume::bounded(1);
        self.rounds.lock().push(tell);
        told
    }

    pub(crate) fn ready(&self) -> Option<Connection> {
        self.ready.lock().clone()
    }

    pub(super) fn connection_round(&self) -> (u64, Option<Connection>) {
        let connection = self.ready.lock();
        (self.round(), connection.clone())
    }

    pub(crate) fn round(&self) -> u64 {
        self.round.load(Ordering::SeqCst)
    }

    /// The records go on to `connection` before everything open, since what follows a session takes what it's sent
    /// into the records.
    pub(crate) fn connected(&self, connection: &Connection) -> Option<RecordsFeed> {
        connection.share(&self.lasting);
        // Goes at client protocol 7. Clients on 6 learn the build in Hello. Use `Hub.status` for display.
        connection.hub_version().clone_into(&mut self.hub_version.lock());
        // Goes at client protocol 7. Only 6 can establish readiness from the JSON records feed.
        let feed = connection.has_control().then(|| {
            self.feed.reconnect(connection);
            self.drafts.reconnect(connection);
            self.feed.clone()
        });
        *self.device.lock() = connection.device().cloned();
        self.uses_records_feed.store(feed.is_some(), Ordering::SeqCst);
        self.on_this_machine.store(connection.hub_on_this_machine(), Ordering::SeqCst);
        self.in_use.connected(connection);
        let mut opened = self.opened.lock();
        opened.connection = Some(connection.clone());
        opened.reconnect_lists(Some(connection));
        if feed.is_some() {
            opened.each.retain(|open| open.carry_on(connection));
        }
        feed
    }

    pub(crate) fn watch_projects(&self) -> crate::ProjectWatch {
        let mut opened = self.opened.lock();
        let Opened { connection, projects, .. } = &mut *opened;
        projects.watch(connection.as_ref())
    }

    pub(crate) fn watch_providers(&self) -> crate::ListWatch<Configurations> {
        let mut opened = self.opened.lock();
        let Opened { connection, providers, .. } = &mut *opened;
        providers.watch(connection.as_ref())
    }

    pub(crate) fn watch_updates(&self) -> crate::ListWatch<UpdateStatus> {
        let mut opened = self.opened.lock();
        let Opened { connection, updates, .. } = &mut *opened;
        updates.watch(connection.as_ref())
    }

    pub(crate) fn watch_switches(&self) -> crate::ListWatch<Switches> {
        let mut opened = self.opened.lock();
        let Opened { connection, switches, .. } = &mut *opened;
        switches.watch(connection.as_ref())
    }

    pub(crate) fn watch_limits(&self) -> crate::ListWatch<Heard> {
        let mut opened = self.opened.lock();
        let Opened { connection, limits, .. } = &mut *opened;
        limits.watch(connection.as_ref())
    }

    pub(crate) fn watch_catalog(&self) -> crate::ListWatch<Catalog> {
        let mut opened = self.opened.lock();
        let Opened { connection, catalog, .. } = &mut *opened;
        catalog.watch(connection.as_ref())
    }

    /// Re-opens the catalog subscription on the current connection when it previously failed or went stale.
    pub(crate) fn retry_catalog(&self) {
        let opened = self.opened.lock();
        if let Some(connection) = opened.connection.as_ref() {
            opened.catalog.retry(connection);
        }
    }

    pub(crate) fn forget_lists(&self) {
        self.opened.lock().reconnect_lists(None);
    }

    pub(crate) fn set_ready(&self, ready: Option<Connection>) {
        let mut was = self.ready.lock();
        let new_round = was.is_none() && ready.is_some();
        if new_round {
            self.round.fetch_add(1, Ordering::SeqCst);
        }
        *was = ready;
        drop(was);
        if new_round {
            // One that's full has been told already, and one whose receiver has gone is let go of.
            self.rounds.lock().retain(|tell| !matches!(tell.try_send(()), Err(flume::TrySendError::Disconnected(()))));
        }
    }

    /// Started under the lock a new connection takes to carry what's open on to it, so nothing opened as one comes is
    /// left on the one before.
    pub(crate) fn open<T>(
        &self,
        start: impl FnOnce(Option<&Connection>) -> T,
        carried: impl FnOnce(&T) -> Box<dyn Carried>,
    ) -> T {
        let mut opened = self.opened.lock();
        opened.each.retain(|open| !open.gone());
        // The carried sessions, logs and terminals still follow the JSON records feed.
        let open = start(opened.connection.as_ref().filter(|c| c.has_control()));
        opened.each.push(carried(&open));
        open
    }

    /// Release the link's references. Calls and draft flushes already started can finish on their own.
    pub(crate) fn let_go(&self) -> Option<Connection> {
        *self.ready.lock() = None;
        self.in_use.let_go();
        self.opened.lock().connection.take()
    }

    pub(crate) fn drain_commands(&self) -> Option<crate::Work> {
        let connection = self.opened.lock().connection.clone()?;
        connection.drain_commands()
    }
}
