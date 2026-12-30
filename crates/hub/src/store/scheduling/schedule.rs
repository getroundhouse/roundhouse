use protocol::model::{ChatId, Seq};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::super::{OneValue, Store, StoreError, lock, seq_of};
use super::commit::{Commit, Committed};
use super::rows;
use super::spoken::Reading;
use crate::scheduling::SavedSchedule;

/// What the chat's task decides from. Only the task writes it, but for a prompt that another chat's commit adds. That
/// always enters the log, so a log that has moved on shows the copy here is out of date.
pub(crate) struct Schedule {
    pub(crate) id: ChatId,
    resident: Option<Resident>,
    pub(super) reading: Option<Reading>,
    committed: Option<Committed>,
}

struct Resident {
    saved: SavedSchedule,
    /// The end of the chat's log, as of the same snapshot.
    through: Seq,
}

impl Resident {
    fn read(tx: &Transaction<'_>, id: &ChatId) -> Result<Self, StoreError> {
        Ok(Self { through: end_of_log(tx, id)?, saved: rows::read_schedule(tx, id)? })
    }
}

impl Schedule {
    pub(crate) fn new(id: ChatId) -> Self {
        Self { id, resident: None, reading: None, committed: None }
    }

    pub(crate) fn read(&mut self, store: &Store) -> Result<&SavedSchedule, StoreError> {
        let resident = match &mut self.resident {
            Some(resident) => resident,
            slot => {
                let mut conn = lock(&store.reader);
                slot.insert(Resident::read(&conn.transaction()?, &self.id)?)
            }
        };
        Ok(&resident.saved)
    }

    /// Another chat's commit or a workspace's can reach the chat late. Check before deciding.
    pub(crate) fn refresh(&mut self, store: &Store) -> Result<(), StoreError> {
        let Some(resident) = &mut self.resident else { return Ok(()) };
        let mut conn = lock(&store.reader);
        let tx = conn.transaction()?;
        if end_of_log(&tx, &self.id)? != resident.through {
            *resident = Resident::read(&tx, &self.id)?;
            // Clients hear of what the other chat's commit put in this one.
            self.committed.get_or_insert_default().refresh_chat();
            return Ok(());
        }
        resident.saved.hold = rows::read_hold(&tx, &self.id)?;
        Ok(())
    }

    /// The end of the log as of the schedule last read or written.
    pub(crate) fn logged_through(&self) -> Option<Seq> {
        self.resident.as_ref().map(|resident| resident.through)
    }

    pub(crate) fn committed(&self) -> Option<&Committed> {
        self.committed.as_ref()
    }

    /// Everything committed since the last call, for whoever tells clients and other chats of it.
    pub(crate) fn take_committed(&mut self) -> Option<Committed> {
        self.committed.take()
    }

    /// One transaction for the chat's schedule and all that goes with it, including the receipt of the operation it's
    /// for. So an operation makes at most one change. An error keeps none of it. `change` gets the schedule as it is
    /// now, with its hold, and whatever it leaves there is saved.
    pub(in crate::store) fn change<T, E: From<StoreError> + From<rusqlite::Error>>(
        &mut self,
        store: &Store,
        change: impl FnOnce(&Commit<'_>, &ChatId, i64, &mut SavedSchedule) -> Result<T, E>,
    ) -> Result<T, E> {
        self.change_on(store, &mut lock(&store.writer), change)
    }

    pub(super) fn change_on<T, E: From<StoreError> + From<rusqlite::Error>>(
        &mut self,
        store: &Store,
        conn: &mut Connection,
        change: impl FnOnce(&Commit<'_>, &ChatId, i64, &mut SavedSchedule) -> Result<T, E>,
    ) -> Result<T, E> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (id, end) = (&self.id, end_of_log(&tx, &self.id)?);
        // A change that fails leaves none, and the next read starts again from what was committed.
        let advanced = self.resident.as_ref().is_some_and(|resident| resident.through != end);
        let resident = self.resident.take().filter(|_| !advanced);
        let mut saved = match resident {
            Some(Resident { mut saved, .. }) => {
                saved.hold = rows::read_hold(&tx, id)?;
                saved
            }
            None => rows::read_schedule(&tx, id)?,
        };
        let before = super::Phase::saved(&saved);
        let speaker = saved.interaction.device().map(|device| device.id.clone());
        let commit = Commit::new(&tx, self.reading.as_ref().map(|reading| &reading.through));
        let result = change(&commit, id, store.clock.now_ms(), &mut saved)?;
        saved.undecided = rows::read_undecided(&tx, id)?;
        let needs_changed = rows::save_changes(&tx, id, before, &saved)? || commit.replied.get();
        let queue_changed = commit.queue_changed.get();
        let tasks_changed = commit.tasks_changed.get();
        let (mut committed, receipt) = commit.finish(id);
        if advanced || needs_changed {
            committed.refresh_chat();
        }
        let through = end_of_log(&tx, id)?;
        store.commit_rpc(tx, || receipt)?;
        if queue_changed {
            store.queue_changed(id);
        }
        if tasks_changed {
            store.background_changed(id);
        }
        if committed.events.iter().any(|logged| logged.event.body.approval_change().is_some()) {
            store.decision_changed(id);
        }
        if needs_changed {
            store.needs_changed();
        }
        if speaker.as_ref() != saved.interaction.device().map(|device| &device.id) {
            store.conversations_changed();
        }
        self.reading.take_if(|reading| !reading.goes_on(&saved.interaction));
        self.resident = Some(Resident { saved, through });
        self.committed.get_or_insert_default().extend(committed);
        Ok(result)
    }
}

impl Store {
    pub(crate) fn end_of_log(&self, id: &ChatId) -> Result<Seq, StoreError> {
        end_of_log(&lock(&self.reader), id)
    }
}

pub(in crate::store) fn end_of_log(conn: &Connection, id: &ChatId) -> Result<Seq, StoreError> {
    let read = "SELECT last_seq FROM chats WHERE id = ?";
    let end = conn.prepare_cached(read)?.query_row([id.as_str()], |row| seq_of(row, OneValue)).optional()?;
    end.ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
}
