use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use error::StoreError;
use parking_lot::{Mutex, MutexGuard};
use protocol::event::ChatEvent;
use protocol::model::{Account, Place, Rev, Seq};
use rusqlite::{Connection, Row, Transaction};
use schema::{Database, migrate_telling, open_connection};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::columns::{At, ByColumn, Column, OneValue};
use super::search::Finder;
use super::{error, schema};
use crate::clock::Clock;
use crate::error::JsonProblem;

pub struct Store {
    /// One writer, which is what gives each chat a gapless sequence.
    pub(super) writer: Mutex<Connection>,
    /// A separate connection, so a large read doesn't delay an agent's events. WAL allows this.
    pub(super) reader: Mutex<Connection>,
    /// Transcript searches can read a whole chat. Keep the other reads moving meanwhile.
    pub(super) finder: Mutex<Finder>,
    pub(super) database: Database,
    pub(super) clock: Clock,
    pub(super) chat_reads: super::chat_lists::Reads,
    pub(super) project_changes: tokio::sync::watch::Sender<()>,
    pub(super) sidebar_changes: tokio::sync::watch::Sender<()>,
    pub(super) grant_changes: tokio::sync::watch::Sender<()>,
}

/// The waiting future owns the deadline. A blocking scan can outlive it.
pub(crate) struct Scan(Weak<Instant>);

impl Scan {
    pub(crate) fn new(deadline: &Arc<Instant>) -> Self {
        Self(Arc::downgrade(deadline))
    }

    pub(crate) fn active(&self) -> bool {
        self.until().is_some()
    }

    pub(super) fn check(&self) -> Result<(), StoreError> {
        self.active().then_some(()).ok_or(StoreError::SearchLimit)
    }

    #[cfg(test)]
    pub(crate) fn owner_dropped(&self) -> bool {
        self.0.strong_count() == 0
    }

    pub(super) fn until(&self) -> Option<Instant> {
        self.0.upgrade().map(|t| *t).filter(|t| *t > Instant::now())
    }
}

impl Store {
    /// Check again after waiting so a cancelled scan never starts reading.
    pub(super) fn reader_for(&self, scan: &Scan) -> Option<MutexGuard<'_, Connection>> {
        self.reader.try_lock_until(scan.until()?).filter(|_| scan.active())
    }

    pub(super) fn finder_for(&self, scan: &Scan) -> Option<MutexGuard<'_, Finder>> {
        self.finder.try_lock_until(scan.until()?).filter(|_| scan.active())
    }
}

pub struct Appended {
    pub event: ChatEvent,
    /// The person sent it, so it moved when they were last active, as the chat records.
    pub by_the_person: bool,
    /// When the person sent it and that changed when the account was last used.
    pub account: Option<Account>,
    /// It changed a subagent's record.
    pub(crate) subagent: bool,
    /// It opened or closed a question.
    pub(crate) question: bool,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// By the hub's clock, or the end of time.
pub(crate) fn later_ms(at_ms: i64, by: std::time::Duration) -> i64 {
    at_ms.saturating_add(i64::try_from(by.as_millis()).unwrap_or(i64::MAX))
}

pub(super) fn lock<T>(conn: &Mutex<T>) -> MutexGuard<'_, T> {
    conn.lock()
}

/// Its `snake_case` serde name.
pub(super) fn text_of<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => unreachable!("only used with unit enums"),
    }
}

pub(super) fn rev_of(row: &Row<'_>, column: impl At) -> rusqlite::Result<Rev> {
    Ok(Rev::new(row.at::<i64>(column)?.cast_unsigned()))
}

pub(super) fn seq_of(row: &Row<'_>, column: impl At) -> rusqlite::Result<Seq> {
    Ok(Seq::new(row.at::<i64>(column)?.cast_unsigned()))
}

pub(super) fn place_of(row: &Row<'_>, column: impl At) -> rusqlite::Result<Place> {
    Ok(Place::new(row.at::<i64>(column)?.cast_unsigned()))
}

pub(super) fn seq_column(seq: Seq) -> i64 {
    column_number(seq.get())
}

pub(super) fn place_column(place: Place) -> i64 {
    column_number(place.get())
}

/// One a client sends can be past the furthest a column holds, which is past every event, so it's that rather than
/// wrapping round to before the first.
fn column_number(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

impl Store {
    pub(crate) fn transaction<T>(
        &self,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        Self::transaction_on(&mut lock(&self.writer), write)
    }

    pub(crate) fn transaction_until<T>(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<rrpc::Result<T>, StoreError> {
        self.with_writer_until(deadline, authorize, |writer| Self::transaction_on(writer, write))
    }

    /// Check the original registration after queueing, before starting the transaction.
    pub(super) fn with_writer_until<T>(
        &self,
        deadline: Instant,
        authorize: impl FnOnce() -> rrpc::Result<()>,
        write: impl FnOnce(&mut Connection) -> Result<T, StoreError>,
    ) -> Result<rrpc::Result<T>, StoreError> {
        let Some(mut writer) = self.writer_until(Some(deadline)) else { return Ok(Err(rrpc::Error::Timeout)) };
        if let Err(error) = authorize() {
            return Ok(Err(error));
        }
        write(&mut writer).map(Ok)
    }

    pub(super) fn transaction_on<T>(
        conn: &mut Connection,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let tx = conn.transaction()?;
        let value = write(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// `None` if there was nothing to remove.
    pub(super) fn delete(&self, table: &str, id: &str) -> Result<Option<Rev>, StoreError> {
        let conn = lock(&self.writer);
        let deleted = conn.execute(&format!("DELETE FROM {table} WHERE id = ?"), [id])?;
        Ok(if deleted == 0 { None } else { Some(current_rev(&conn)?) })
    }

    /// The current revision, for a list of what the hub keeps only in memory, read under the lock every change to them
    /// takes.
    pub fn current_rev(&self) -> Result<Rev, StoreError> {
        Ok(current_rev(&lock(&self.reader))?)
    }

    pub(crate) fn current_rev_for(&self, scan: &Scan) -> Result<Rev, StoreError> {
        let reader = self.reader_for(scan).ok_or(StoreError::ListExpired)?;
        Ok(current_rev(&reader)?)
    }

    /// Takes the next revision, for a record the hub keeps only in memory, such as a terminal's, from the counter every
    /// record's comes from, so clients order it among the rest.
    pub fn next_rev(&self) -> Result<Rev, StoreError> {
        self.bump("rev").map(Rev::new)
    }

    pub(super) fn bump(&self, name: &str) -> Result<u64, StoreError> {
        Ok(bump(&lock(&self.writer), name)?)
    }
}

pub(super) fn bump(conn: &Connection, name: &str) -> rusqlite::Result<u64> {
    let value: i64 =
        conn.query_row("UPDATE counters SET value = value + 1 WHERE name = ? RETURNING value", [name], OneValue::read)?;
    Ok(value.cast_unsigned())
}

/// On the writer, the one its last change made.
pub(super) fn current_rev(conn: &Connection) -> rusqlite::Result<Rev> {
    Ok(Rev::new(
        conn.query_row("SELECT value FROM counters WHERE name = 'rev'", [], OneValue::read::<i64>)?.cast_unsigned(),
    ))
}

pub(super) fn text_at<T: DeserializeOwned>(row: &Row<'_>, column: Column) -> rusqlite::Result<T> {
    text_from(column, row.at(column)?)
}

pub(super) fn maybe_text_at<T: DeserializeOwned>(row: &Row<'_>, column: Column) -> rusqlite::Result<Option<T>> {
    row.at::<Option<String>>(column)?.map(|text| text_from(column, text)).transpose()
}

/// One it can't read is an error that names the column.
pub(super) fn text_from<T: DeserializeOwned>(column: Column, text: String) -> rusqlite::Result<T> {
    serde_json::from_value(Value::String(text)).map_err(|e| column.unreadable(rusqlite::types::Type::Text, Box::new(e)))
}

/// One it can't read is an error that names the column.
pub(super) fn required_json_at<T: DeserializeOwned>(row: &Row<'_>, column: impl At) -> rusqlite::Result<T> {
    json_from(column, &row.at::<String>(column)?)
}

/// One it can't read is an error that names the column.
pub(super) fn json_from<T: DeserializeOwned>(column: impl At, json: &str) -> rusqlite::Result<T> {
    serde_json::from_str(json)
        .map_err(|e| column.unreadable(rusqlite::types::Type::Text, Box::new(JsonProblem::from(e))))
}

/// Only a hub writes it. `None` when it holds nothing, or what this build can't read, and each caller says what that
/// means there.
pub(super) fn json_at<T: DeserializeOwned>(row: &Row<'_>, column: impl At) -> rusqlite::Result<Option<T>> {
    Ok(row.at::<Option<String>>(column)?.and_then(|json| serde_json::from_str(&json).ok()))
}

impl Store {
    /// Opens the database at `path`, migrating it if it's older, and saving a copy in `backups_dir` before it does.
    pub fn open(path: &Path, backups_dir: &Path) -> Result<Self, StoreError> {
        Self::open_telling(path, backups_dir, &mut |_| {})
    }

    /// Tells what percentage of the migrations has run, as it changes.
    pub(crate) fn open_telling(path: &Path, backups_dir: &Path, tell: &mut dyn FnMut(u8)) -> Result<Self, StoreError> {
        let mut writer = open_connection(path)?;
        migrate_telling(&mut writer, Some(backups_dir), tell)?;
        let reader = open_connection(path)?;
        let finder = open_connection(path)?;
        Ok(Self {
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
            finder: Mutex::new(Finder::new(finder)),
            database: Database::File(path.to_path_buf()),
            clock: Clock::system(),
            chat_reads: super::chat_lists::Reads::default(),
            project_changes: tokio::sync::watch::Sender::new(()),
            sidebar_changes: tokio::sync::watch::Sender::new(()),
            grant_changes: tokio::sync::watch::Sender::new(()),
        })
    }

    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// Every write goes through the writer, so one asked for after this is never made. The last connection to close
    /// still moves the WAL into `hub.db`, which SQLite only does while no other connection has read it, so another
    /// hub's first read waits until that's done.
    pub(crate) fn stop_writing(&self) {
        MutexGuard::leak(lock(&self.writer));
    }

    /// Whether the writer is held, as it is for good once [`Store::stop_writing`] has run, and while a write is under
    /// way.
    #[cfg(test)]
    pub(crate) fn writer_is_held(&self) -> bool {
        self.writer.is_locked()
    }

    /// Every write asked for meanwhile waits, as it would for one under way.
    #[cfg(test)]
    pub(crate) fn holding_writes(&self) -> MutexGuard<'_, Connection> {
        lock(&self.writer)
    }

    /// Fails every write that takes a revision, until [`Store::give_revisions`].
    #[cfg(test)]
    pub(crate) fn refuse_revisions(&self) {
        let refuse = "CREATE TRIGGER no_rev BEFORE UPDATE ON counters WHEN OLD.name = 'rev' BEGIN SELECT RAISE(ABORT, 'no'); END";
        self.holding_writes().execute_batch(refuse).unwrap();
    }

    #[cfg(test)]
    pub(crate) fn give_revisions(&self) {
        self.holding_writes().execute_batch("DROP TRIGGER no_rev").unwrap();
    }
}
