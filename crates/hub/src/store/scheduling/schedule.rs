use protocol::model::{ChatId, Rev, Seq};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use super::super::{Columns, Fact, Store, StoreError, columns, lock, rev_of, seq_of};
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
            return Ok(());
        }
        let hold = rows::read_hold(&tx, &self.id)?;
        if std::mem::replace(&mut resident.saved.hold, hold) != hold {
            self.report(Fact::Work);
        }
        Ok(())
    }

    /// The end of the log as of the schedule last read or written.
    pub(crate) fn logged_through(&self) -> Option<Seq> {
        self.resident.as_ref().map(|resident| resident.through)
    }

    /// What changed without a commit to this chat.
    pub(crate) fn report(&mut self, fact: Fact) {
        self.committed.get_or_insert_default().facts.push(fact);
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
        let id = &self.id;
        let (end, rev) = position(&tx, id)?;
        // A change that fails leaves none, and the next read starts again from what was committed.
        let resident = self.resident.take().filter(|resident| resident.through == end);
        let mut saved = match resident {
            Some(Resident { saved, .. }) => saved,
            None => rows::read_schedule(&tx, id)?,
        };
        let (phase, held) = (super::Phase::saved(&saved), saved.hold);
        saved.hold = rows::read_hold(&tx, id)?;
        let commit = Commit::new(&tx, self.reading.as_ref().map(|reading| &reading.through));
        let result = change(&commit, id, store.clock.now_ms(), &mut saved)?;
        saved.undecided = rows::read_undecided(&tx, id)?;
        if rows::save_changes(&commit, id, phase, &saved)? {
            commit.changed(Fact::Attention);
        }
        if saved.hold != held {
            commit.changed(Fact::Work);
        }
        let (mut committed, receipt) = commit.finish(id);
        let (through, moved) = position(&tx, id)?;
        if moved != rev {
            committed.facts.push(Fact::Record);
        }
        store.commit_rpc(tx, || receipt)?;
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
    Ok(position(conn, id)?.0)
}

/// The end of the log and the chat's revision.
fn position(conn: &Connection, id: &ChatId) -> Result<(Seq, Rev), StoreError> {
    columns! { struct Position { last_seq, rev } }
    let c = Position::at(0);
    let read = format!("SELECT {} FROM chats WHERE id = ?", Position::LIST);
    let at = conn
        .prepare_cached(&read)?
        .query_row([id.as_str()], |row| Ok((seq_of(row, c.last_seq)?, rev_of(row, c.rev)?)))
        .optional()?;
    at.ok_or_else(|| StoreError::NotFound { kind: "chat", id: id.to_string() })
}
