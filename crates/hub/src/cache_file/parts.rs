use rusqlite::{Connection, OptionalExtension, TransactionBehavior};
use tracing::warn;

use super::failure::Failure;
use crate::store::columns::OneValue;

pub(crate) struct Part {
    pub(crate) name: &'static str,
    /// Its writes go in transactions of its own, so one that fails leaves nothing half made.
    pub(crate) prepare: fn(&mut Connection) -> rusqlite::Result<()>,
    /// Runs in a transaction it's given.
    pub(crate) empty: fn(&Connection) -> rusqlite::Result<()>,
}

/// Where `prepare` fails because of what's in the file, runs `empty` and `prepare` again, so what can't be made loses
/// only its own rows. A failure because the file is busy, broken or can't be used is returned as it is, with nothing
/// emptied.
pub(crate) fn prepared_or_emptied(
    conn: &mut Connection,
    what: &str,
    prepare: impl Fn(&mut Connection) -> rusqlite::Result<()>,
    empty: impl FnOnce(&Connection) -> rusqlite::Result<()>,
) -> rusqlite::Result<()> {
    let Err(error) = prepare(conn) else { return Ok(()) };
    match Failure::of(&error) {
        Failure::Busy | Failure::Broken | Failure::Unusable => return Err(error),
        Failure::Other => {
            warn!(
                name: "cache.part_emptied",
                part = what,
                %error,
                "Emptying a part of the cache's file, since its tables couldn't be made"
            );
        }
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    empty(&tx)?;
    tx.commit()?;
    prepare(conn)
}

/// Whether a table, a view, an index or a trigger, and nothing where there's none.
pub(crate) fn drop_named<'a>(conn: &Connection, names: impl IntoIterator<Item = &'a str>) -> rusqlite::Result<()> {
    for name in names {
        // Looked up again for each, since dropping a table drops its indexes and triggers too.
        let kind: Option<String> =
            conn.query_row("SELECT type FROM sqlite_schema WHERE name = ?", [name], OneValue::read).optional()?;
        if let Some(kind) = kind {
            // SQLite's own word for what it is, `table`, `view`, `index` or `trigger`, is the word that drops it.
            conn.execute_batch(&format!("DROP {kind} \"{}\"", name.replace('"', "\"\"")))?;
        }
    }
    Ok(())
}
