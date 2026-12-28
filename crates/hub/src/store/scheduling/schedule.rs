use std::collections::HashMap;

use protocol::model::{ClientDevice, ClientMessageId, Seq, SessionId};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::super::{OneValue, Store, StoreError, lock, seq_of};
use super::commit::{Commit, Committed};
use super::rows;
use super::spoken::Reading;
use super::summary::project_on;
use crate::scheduling::SavedSession;

/// What the chat's task decides from. Only the task writes it, but for a prompt that another chat's commit adds. That
/// always enters the log, so a log that has moved on shows the copy here is out of date.
pub(crate) struct Schedule {
    pub(crate) id: SessionId,
    resident: Option<Resident>,
    pub(super) reading: Option<Reading>,
    committed: Option<Committed>,
    /// Device names are known only for prompts sent through this hub.
    pub(super) devices: HashMap<ClientMessageId, ClientDevice>,
    current: Option<ClientDevice>,
}

struct Resident {
    saved: SavedSession,
    /// The end of the chat's log, as of the same snapshot.
    through: Seq,
}

impl Resident {
    fn read(tx: &Transaction<'_>, id: &SessionId) -> Result<Self, StoreError> {
        Ok(Self { through: end_of_log(tx, id)?, saved: rows::read_session(tx, id)? })
    }
}

impl Schedule {
    pub(crate) fn new(id: SessionId) -> Self {
        Self { id, resident: None, reading: None, committed: None, devices: HashMap::new(), current: None }
    }

    pub(crate) fn prompted_from(&self) -> Option<&ClientDevice> {
        self.current.as_ref()
    }

    pub(crate) fn read(&mut self, store: &Store) -> Result<&SavedSession, StoreError> {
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
            self.committed.get_or_insert_default();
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
        change: impl FnOnce(&Commit<'_>, &SessionId, i64, &mut SavedSession) -> Result<T, E>,
    ) -> Result<T, E> {
        self.change_on(store, &mut lock(&store.writer), change)
    }

    pub(super) fn change_on<T, E: From<StoreError> + From<rusqlite::Error>>(
        &mut self,
        store: &Store,
        conn: &mut Connection,
        change: impl FnOnce(&Commit<'_>, &SessionId, i64, &mut SavedSession) -> Result<T, E>,
    ) -> Result<T, E> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (id, end) = (&self.id, end_of_log(&tx, &self.id)?);
        // A change that fails leaves none, and the next read starts again from what was committed.
        let resident = self.resident.take().filter(|resident| resident.through == end);
        let mut saved = match resident {
            Some(Resident { mut saved, .. }) => {
                saved.hold = rows::read_hold(&tx, id)?;
                saved
            }
            None => rows::read_session(&tx, id)?,
        };
        let commit = Commit::new(&tx, self.reading.as_ref().map(|reading| &reading.through));
        let result = change(&commit, id, store.clock.now_ms(), &mut saved)?;
        saved.undecided = rows::read_undecided(&tx, id)?;
        save_on(&tx, id, &saved)?;
        let taken = commit.taken.take();
        let (committed, receipt) = commit.finish(id);
        let through = end_of_log(&tx, id)?;
        store.commit_rpc(tx, || receipt)?;
        if let Some(taken) = taken {
            self.current = self.devices.remove(&taken);
        }
        if self.devices.len() > saved.queue.len() {
            self.devices.retain(|id, _| saved.queue.iter().any(|prompt| prompt.id == *id));
        }
        self.reading.take_if(|reading| !reading.goes_on(&saved.interaction));
        self.resident = Some(Resident { saved, through });
        self.committed.get_or_insert_default().extend(committed);
        Ok(result)
    }
}

/// With what the chat's own record says of it.
pub(super) fn save_on(tx: &Transaction<'_>, id: &SessionId, saved: &SavedSession) -> Result<(), StoreError> {
    rows::write_session(tx, id, saved)?;
    project_on(tx, id, saved)
}

fn end_of_log(conn: &Connection, id: &SessionId) -> Result<Seq, StoreError> {
    let read = "SELECT last_seq FROM chats WHERE id = ?";
    let end = conn.prepare_cached(read)?.query_row([id.as_str()], |row| seq_of(row, OneValue)).optional()?;
    end.ok_or_else(|| StoreError::NotFound { kind: "session", id: id.to_string() })
}
