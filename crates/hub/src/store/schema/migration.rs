use std::path::{Path, PathBuf};

use migrations::{AT_FLOOR, MIGRATIONS};
use rusqlite::Connection;
use tracing::info;
use update_feed::{FLOOR, Floor};

use super::super::backup::back_up;
use super::super::{OneValue, StoreError};
use super::migrations;
use super::progress::Progress;

/// Each runs in its own transaction, which commits only once it's done, so one that fails part way leaves the database
/// as the step before left it.
#[derive(Clone, Copy)]
pub(super) enum Migration {
    Sql(&'static str),
    Rust(fn(&rusqlite::Transaction<'_>) -> Result<(), StoreError>),
    /// Reads a table that grows with every chat, which takes minutes for a large database, so it says how far it's got.
    Walk(fn(&rusqlite::Transaction<'_>, &mut Progress<'_>) -> Result<(), StoreError>),
}

pub(crate) fn open_connection(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "FULL")?;
    // Whichever connection closes last can checkpoint. On a Mac, flush the drive cache before SQLite reuses
    // the log so the copied pages reach disk first.
    conn.pragma_update(None, "checkpoint_fullfsync", true)?;
    configure(conn)
}

pub(crate) fn open_memdb_connection(uri: &str) -> rusqlite::Result<Connection> {
    let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
        | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
        | rusqlite::OpenFlags::SQLITE_OPEN_URI;
    let conn = Connection::open_with_flags(uri, flags)?;
    configure(conn)
}

/// Where a store's database is, for work that opens a separate connection to it.
pub(crate) enum Database {
    File(PathBuf),
    Memory(String),
}

impl Database {
    /// It never writes or checkpoints, so it takes none of what [`open_connection`] sets for those.
    pub(crate) fn read_only(&self) -> rusqlite::Result<Connection> {
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let conn = match self {
            Self::File(path) => Connection::open_with_flags(path, flags),
            Self::Memory(uri) => Connection::open_with_flags(uri, flags | rusqlite::OpenFlags::SQLITE_OPEN_URI),
        }?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(conn)
    }
}

fn configure(conn: Connection) -> rusqlite::Result<Connection> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    super::super::search::register(&conn)?;
    Ok(conn)
}

/// A build that updates from any release would need every migration from the first, which this one doesn't have, so it
/// doesn't build without a floor.
pub(super) const STARTS_AT: Floor = match FLOOR {
    Some(floor) => floor,
    None => panic!("the hub's schema starts at its floor"),
};

/// Counting the floor's migrations.
#[cfg(test)]
pub(super) const KNOWN: usize = STARTS_AT.migrations + MIGRATIONS.len();

/// One that an older build wrote is copied into `backups_dir` first, since a build from before a migration can't open
/// what it leaves. `None` for a store that keeps no copies of itself, as one in memory, which no build opens again.
pub(crate) fn migrate(conn: &mut Connection, backups_dir: Option<&Path>) -> Result<(), StoreError> {
    migrate_telling(conn, backups_dir, &mut |_| {})
}

/// Tells how much of the update is done as a percentage, from before the copy is made. A database with nothing to run
/// tells nothing.
pub(crate) fn migrate_telling(
    conn: &mut Connection,
    backups_dir: Option<&Path>,
    tell: &mut dyn FnMut(u8),
) -> Result<(), StoreError> {
    migrate_through(conn, backups_dir, MIGRATIONS, tell)
}

/// Runs the migrations until `target` have run, counting the floor's. It can't make a database older than the floor.
#[cfg(test)]
pub(crate) fn migrate_to(conn: &mut Connection, backups_dir: Option<&Path>, target: usize) -> Result<(), StoreError> {
    let since = target.checked_sub(STARTS_AT.migrations).expect("a database at the floor or newer");
    migrate_through(conn, backups_dir, &MIGRATIONS[..since], &mut |_| {})
}

/// Makes a new database at the floor, then runs those of `since` it hasn't run, so a test can stop short of this
/// build's migrations, or add one that fails. A new database counts the floor's migrations as run.
pub(super) fn migrate_through(
    conn: &mut Connection,
    backups_dir: Option<&Path>,
    since: &[Migration],
    tell: &mut dyn FnMut(u8),
) -> Result<(), StoreError> {
    let Floor { release, migrations: at_floor } = STARTS_AT;
    let known = at_floor + since.len();
    let version = schema_version(conn)?;
    if version > known {
        return Err(StoreError::TooNew { found: version, known });
    }
    // A new database holds nothing, so it isn't older than the floor.
    if (1..at_floor).contains(&version) {
        return Err(StoreError::TooOld { found: version, release, migrations: at_floor });
    }
    let pending = since.get(version.saturating_sub(at_floor)..).unwrap_or_default();
    let mut progress = Progress::over(pending, tell);
    if !pending.is_empty() {
        progress.at(0, 1);
    }
    // Only a database that holds something and is about to change, in a store that keeps copies, gets one. If the
    // copy fails, such as on a full disk, the hub doesn't start rather than migrate without one: any update can bring
    // a migration, and nothing would say the way back had gone. The database is untouched at that point, so the build
    // before still opens it.
    if let Some(backups_dir) = backups_dir
        && (1..known).contains(&version)
    {
        let backup = back_up(conn, version, backups_dir)
            .map_err(|source| StoreError::Backup { dir: backups_dir.to_path_buf(), source })?;
        info!(
            name: "database.copy_saved",
            backup = %backup.display(),
            version,
            "Saved a copy of the database before migrating it"
        );
    }
    if version == 0 {
        let tx = conn.transaction()?;
        tx.execute_batch(AT_FLOOR)?;
        tx.pragma_update(None, "user_version", at_floor)?;
        tx.commit()?;
    }
    for (reached, migration) in (known - pending.len() + 1..).zip(pending) {
        progress.starts(migration);
        let tx = conn.transaction()?;
        match migration {
            Migration::Sql(sql) => tx.execute_batch(sql)?,
            Migration::Rust(migrate) => migrate(&tx)?,
            Migration::Walk(migrate) => migrate(&tx, &mut progress)?,
        }
        tx.pragma_update(None, "user_version", reached)?;
        tx.commit()?;
        progress.at(1, 1);
    }
    Ok(())
}

pub(super) fn schema_version(conn: &Connection) -> rusqlite::Result<usize> {
    let version: i64 = conn.pragma_query_value(None, "user_version", OneValue::read)?;
    // Negative isn't something this code ever writes, so it counts as newer.
    Ok(usize::try_from(version).unwrap_or(usize::MAX))
}
