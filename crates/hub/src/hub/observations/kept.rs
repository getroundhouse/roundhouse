use std::collections::HashMap;
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;
use protocol::client::{ApiError, ObservationNotice};
use protocol::model::{Level, Observation, Observed, Rev};
use tokio::sync::{Mutex as AsyncMutex, watch};
use tracing::warn;

use super::file::Write;
use super::keepers::{Keeper, Unkeeping};
use super::kinds::{GoesWith, Kind};
use super::tables::Tables;
use super::writer::Writer;
use crate::cache_file::CacheFile;
use crate::store::Store;

pub(crate) struct Observations {
    /// Held from before an observation's change takes its revision until its notice is sent, and while every record is
    /// listed. An observation and a record are in different files, so a change can't take its revision in a record's
    /// transaction.
    pub(super) changing: AsyncMutex<()>,
    #[cfg(test)]
    changing_waiters: AtomicUsize,
    pub(super) tables: Mutex<Tables>,
    pub(super) writer: Writer,
}

pub(crate) struct Table<K: Kind> {
    pub(super) kept: HashMap<K::Of, Kept<K::Value>>,
    pub(super) keepers: HashMap<K::Of, Keeper>,
    pub(super) all_kept_current: bool,
    /// Sent to as anything it keeps is said anew or forgotten, for a list a client reads of the whole kind.
    changes: watch::Sender<()>,
}

impl<K: Kind> Default for Table<K> {
    fn default() -> Self {
        let changes = watch::Sender::new(());
        Self { kept: HashMap::new(), keepers: HashMap::new(), all_kept_current: false, changes }
    }
}

pub(super) struct Kept<V> {
    pub(super) said: Said<V>,
    pub(super) rev: Rev,
}

#[derive(Clone)]
pub(super) struct Said<V> {
    pub(super) value: V,
    pub(super) current: bool,
    /// A later read that finds the same moves no revision, so it doesn't move this either, and every client of one
    /// revision is told the same.
    pub(super) as_of_ms: i64,
    pub(super) read_at_ms: i64,
}

impl<V: Clone> Said<V> {
    pub(super) fn observed(&self) -> Observed<V> {
        let value = self.value.clone();
        if self.current { Observed::Current { value } } else { Observed::AsOf { value, as_of_ms: self.as_of_ms } }
    }
}

pub(super) enum Change<V> {
    Read {
        value: V,
        read_at_ms: i64,
    },
    WorkedOut {
        value: V,
        as_of_ms: i64,
    },
    Merged {
        value: V,
        heard_at_ms: i64,
    },
    KeptBy {
        keeper: Keeper,
        at_ms: i64,
    },
    NoLongerKeptBy {
        keeper: Keeper,
        at_ms: i64,
    },
    NoLongerKeptWithItsKind {
        at_ms: i64,
    },
    /// The watch still owns the next read, but its previous value is no longer usable.
    Unreadable,
    Gone,
}

pub(super) enum Step<V> {
    Same,
    /// Read again since, which the file keeps. Nothing is told, and its revision stays.
    Reread(Said<V>),
    /// Says what it said, as its kind compares it, but holds something newer clients aren't told of. Nothing is told.
    Reheard(Said<V>),
    Changed(Changed<V>),
}

pub(super) enum Changed<V> {
    Says(Said<V>),
    Gone,
}

impl<K: Kind> Table<K> {
    /// Whether something keeps it current changes here, since that's told of only through what's read.
    pub(super) fn step(&mut self, of: &K::Of, change: Change<K::Value>) -> Step<K::Value> {
        let kept = self.kept.get(of).map(|kept| &kept.said);
        match change {
            Change::Read { value, read_at_ms } => {
                let current = self.kept_current(of);
                match kept {
                    // A read that began before the one kept, and lands after it, as a slow one can.
                    Some(kept) if kept.read_at_ms > read_at_ms => Step::Same,
                    Some(kept) if kept.value == value && kept.current == current => {
                        Step::Reread(Said { read_at_ms, ..kept.clone() })
                    }
                    _ => Step::Changed(Changed::Says(Said { value, current, as_of_ms: read_at_ms, read_at_ms })),
                }
            }
            Change::WorkedOut { value, as_of_ms } => {
                let current = self.kept_current(of);
                match kept {
                    Some(kept) if kept.value == value && kept.current == current => {
                        if kept.read_at_ms == as_of_ms {
                            Step::Same
                        } else {
                            Step::Reread(Said { read_at_ms: as_of_ms, ..kept.clone() })
                        }
                    }
                    _ => Step::Changed(Changed::Says(Said { value, current, as_of_ms, read_at_ms: as_of_ms })),
                }
            }
            Change::Merged { value, heard_at_ms } => self.merged(of, value, heard_at_ms),
            Change::KeptBy { keeper, at_ms } => self.kept_by(of, keeper, at_ms),
            Change::NoLongerKeptBy { keeper, at_ms } => self.no_longer_kept_by(of, keeper, at_ms),
            Change::NoLongerKeptWithItsKind { at_ms } if !self.kept_current_by_its_keeper(of) => {
                self.unkept(of, K::UNKEPT.at(at_ms))
            }
            Change::NoLongerKeptWithItsKind { .. } => Step::Same,
            Change::Unreadable => self.unkept(of, Unkeeping::Gone),
            Change::Gone => {
                self.keepers.remove(of);
                self.unkept(of, Unkeeping::Gone)
            }
        }
    }

    pub(super) fn kept_current(&self, of: &K::Of) -> bool {
        self.all_kept_current || self.kept_current_by_its_keeper(of)
    }

    fn kept_current_by_its_keeper(&self, of: &K::Of) -> bool {
        self.keepers.get(of).is_some_and(|keeper| keeper.keeps_current())
    }

    fn merged(&self, of: &K::Of, value: K::Value, heard_at_ms: i64) -> Step<K::Value> {
        let (kept, current) = (self.kept.get(of).map(|kept| &kept.said), self.kept_current_by_its_keeper(of));
        let at = kept.map_or(heard_at_ms, |kept| kept.read_at_ms.max(heard_at_ms));
        match kept {
            Some(kept) if kept.value == value && kept.read_at_ms == at => Step::Same,
            Some(kept) if K::says_the_same(&kept.value, &value) && kept.current == current => {
                Step::Reheard(Said { value, read_at_ms: at, ..kept.clone() })
            }
            _ => Step::Changed(Changed::Says(Said { value, current, as_of_ms: at, read_at_ms: at })),
        }
    }

    pub(super) fn value(&self, of: &K::Of) -> Option<&K::Value> {
        self.said(of).map(|said| &said.value)
    }

    pub(super) fn said(&self, of: &K::Of) -> Option<&Said<K::Value>> {
        self.kept.get(of).map(|kept| &kept.said)
    }

    pub(super) fn keep_loaded(&mut self, of: K::Of, value: K::Value, read_at_ms: i64, rev: Rev) {
        let said = Said { value, current: false, as_of_ms: read_at_ms, read_at_ms };
        self.kept.insert(of, Kept { said, rev });
    }

    pub(super) fn reread(&mut self, of: &K::Of, said: Said<K::Value>) {
        if let Some(kept) = self.kept.get_mut(of) {
            kept.said = said;
        }
    }

    pub(super) fn forget(&mut self, of: &K::Of, writer: &Writer) {
        writer.write::<K>(of.clone(), Write::Gone);
        self.kept.remove(of);
        self.changes.send_replace(());
    }

    pub(super) fn change(
        &mut self,
        of: &K::Of,
        changed: Changed<K::Value>,
        rev: Rev,
        writer: &Writer,
    ) -> Option<ObservationNotice> {
        match changed {
            Changed::Says(said) => {
                writer.write::<K>(of.clone(), Write::Says { value: said.value.clone(), read_at_ms: said.read_at_ms });
                let observation = K::observation(of, said.observed(), rev);
                self.kept.insert(of.clone(), Kept { said, rev });
                self.changes.send_replace(());
                observation.map(ObservationNotice::Copy)
            }
            Changed::Gone => {
                self.forget(of, writer);
                K::key(of).map(|observation| ObservationNotice::Removed { observation, rev })
            }
        }
    }
}

impl crate::hub::Hub {
    pub(crate) fn observation<K: Kind>(&self, of: &K::Of) -> Observed<K::Value> {
        K::table(&mut self.observations.tables.lock()).said(of).map_or(Observed::NotKnown, Said::observed)
    }
}

impl Observations {
    /// Each observation it kept is as of when it was read, under one revision newer than any a client holds, since a
    /// client of the hub before can hold any revision that hub gave. Those that go with a record the database doesn't
    /// have are forgotten, so no client is listed them.
    pub(crate) fn open(file: Arc<CacheFile>, store: &Store) -> Self {
        let mut tables = Tables::default();
        match store.next_rev() {
            Ok(rev) => {
                for table in tables.each() {
                    if let Err(error) = table.load(&file, rev) {
                        let table = table.form().map(|form| form.table);
                        warn!(
                            name: "observation.unread",
                            table,
                            %error,
                            "Couldn't read observations from the cache's file"
                        );
                    }
                }
            }
            Err(error) => {
                warn!(
                    name: "observation.revision_unread",
                    %error,
                    "Leaving the observations in the cache's file unread, with no revision for them"
                );
            }
        }
        let writer = Writer::new(file);
        match store.records_there() {
            Ok(there) => {
                // What goes with the hub itself, which has no record, is never gone: it goes only as the hub lets go.
                let gone = |goes_with: GoesWith<'_>| goes_with.record().is_some_and(|record| !there.has(&record));
                tables.forget_of(&gone, &writer);
                // A continuing run won't announce its start again when the worker reconnects.
                let servers = &mut tables.chat_tool_servers;
                for chat in servers.kept.keys().cloned().collect::<Vec<_>>() {
                    if let Some(&run) = there.runs.get(&chat.chat_id) {
                        servers.keepers.insert(chat, Keeper::Run(run));
                    } else {
                        servers.forget(&chat, &writer);
                    }
                }
            }
            // The task that works out GitHub's observations forgets those of workspaces, and their chats', as it
            // starts.
            Err(error) => {
                warn!(
                    name: "observation.database_unsure",
                    %error,
                    "Keeping observations of what the database may not have"
                );
            }
        }
        Self {
            changing: AsyncMutex::new(()),
            #[cfg(test)]
            changing_waiters: AtomicUsize::new(0),
            tables: Mutex::new(tables),
            writer,
        }
    }

    #[cfg(test)]
    pub(crate) fn in_a_test(dir: &std::path::Path, store: &Store) -> Arc<Self> {
        let file = CacheFile::open(&dir.join("cache.db"), &[&super::PART]);
        Arc::new(Self::open(Arc::new(file), store))
    }

    /// Resolves once a change under way has been kept, since what keeps a thing current goes before its time moves.
    #[cfg(test)]
    pub(crate) async fn change_kept(&self) {
        drop(self.changing.lock().await);
    }

    pub(super) async fn lock_changing(&self) -> tokio::sync::MutexGuard<'_, ()> {
        #[cfg(test)]
        struct WaiterGuard<'a>(&'a AtomicUsize);
        #[cfg(test)]
        impl Drop for WaiterGuard<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        #[cfg(test)]
        let _waiting = {
            self.changing_waiters.fetch_add(1, Ordering::SeqCst);
            WaiterGuard(&self.changing_waiters)
        };
        self.changing.lock().await
    }

    #[cfg(test)]
    pub(super) fn changing_waiters(&self) -> usize {
        self.changing_waiters.load(Ordering::SeqCst)
    }

    pub(crate) async fn listed_with<T>(&self, level: &Level, list: impl Future<Output = T>) -> (T, Vec<Observation>) {
        let _changing = self.lock_changing().await;
        let listed = list.await;
        (listed, self.tables.lock().listed(level))
    }

    /// Read under the lock every change takes, so the revision covers no change the list lacks. A record that changes
    /// meanwhile moves the revision too, which costs nothing, since a client compares only this level's copies.
    pub(crate) async fn listed_at(
        &self,
        level: &Level,
        rev_now: impl Future<Output = Result<Rev, ApiError>>,
    ) -> Result<(Vec<Observation>, Rev), ApiError> {
        let _changing = self.lock_changing().await;
        let rev = rev_now.await?;
        Ok((self.tables.lock().listed(level), rev))
    }

    pub(crate) fn keeps<K: Kind>(&self, of: &K::Of) -> bool {
        K::table(&mut self.tables.lock()).kept.contains_key(of)
    }

    /// Take the time and value under one lock, so a concurrent refresh cannot change the time alone.
    pub(crate) fn timed_value<K: Kind>(&self, of: &K::Of) -> Option<(i64, K::Value)> {
        K::table(&mut self.tables.lock()).kept.get(of).map(|kept| (kept.said.read_at_ms, kept.said.value.clone()))
    }

    pub(crate) fn value_of<K: Kind>(&self, of: &K::Of) -> Option<K::Value> {
        K::table(&mut self.tables.lock()).kept.get(of).map(|kept| kept.said.value.clone())
    }

    /// Changes each time anything of the kind is said anew or forgotten.
    pub(crate) fn changes_of<K: Kind>(&self) -> watch::Receiver<()> {
        K::table(&mut self.tables.lock()).changes.subscribe()
    }

    pub(crate) fn values_of<K: Kind>(&self) -> HashMap<K::Of, K::Value> {
        K::table(&mut self.tables.lock()).kept.iter().map(|(of, kept)| (of.clone(), kept.said.value.clone())).collect()
    }

    /// `None` while it isn't known.
    pub(crate) fn read_at<K: Kind>(&self, of: &K::Of) -> Option<i64> {
        K::table(&mut self.tables.lock()).kept.get(of).map(|kept| kept.said.read_at_ms)
    }

    #[cfg(test)]
    pub(crate) fn keep_as_read<K: Kind>(&self, of: K::Of, value: K::Value, read_at_ms: i64) {
        K::table(&mut self.tables.lock()).keep_loaded(of, value, read_at_ms, Rev::new(1));
    }

    #[cfg(test)]
    pub(crate) fn forget_for_a_test<K: Kind>(&self, of: &K::Of) {
        K::table(&mut self.tables.lock()).kept.remove(of);
    }

    pub(crate) fn kept_of<K: Kind>(&self) -> Vec<K::Of> {
        K::table(&mut self.tables.lock()).kept.keys().cloned().collect()
    }
}
