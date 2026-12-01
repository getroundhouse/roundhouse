use protocol::model::{RepoLink, RepoUrl};
use rusqlite::{Transaction, params};

use crate::store::{ByColumn, Columns, OneValue, StoreError, columns};

/// Nothing has read or written it since the hub left GitHub to the machine on the local provider, and a hub that did
/// refuses a database from a newer build, so nothing is carried.
pub(super) const PUSH_AROUND_DROPPED: &str = r"
    ALTER TABLE repos DROP COLUMN push_around;
";

columns! {
    struct AddressColumns { id, url }
}

/// Adds each repository's link, as JSON, which moves its revision. A repository whose address a worker read before is
/// linked by it at once where it isn't on github.com, and one on github.com is left to the hub, which asks GitHub as
/// it starts.
pub(super) fn links(tx: &Transaction<'_>) -> Result<(), StoreError> {
    tx.execute_batch(
        "ALTER TABLE repos ADD COLUMN link TEXT;
         DROP TRIGGER repos_rev_on_update;
         CREATE TRIGGER repos_rev_on_update AFTER UPDATE OF name, path, url, link, created_at_ms ON repos
             WHEN NEW.rev = OLD.rev BEGIN
             UPDATE counters SET value = value + 1 WHERE name = 'rev';
             UPDATE repos SET rev = (SELECT value FROM counters WHERE name = 'rev') WHERE rowid = NEW.rowid;
         END;",
    )?;
    let c = AddressColumns::at(0);
    let rows = tx
        .prepare(&format!("SELECT {} FROM repos WHERE url IS NOT NULL", AddressColumns::LIST))?
        .query_map([], |row| Ok((row.at::<String>(c.id)?, row.at::<String>(c.url)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut write = tx.prepare("UPDATE repos SET link = ?2 WHERE id = ?1")?;
    // An address that can't be one, which only a database changed by hand holds, is left for the hub to refuse as it
    // reads the row.
    let plain = rows.into_iter().filter_map(|(id, url)| Some((id, RepoUrl::try_from(url).ok()?)));
    for (id, url) in plain.filter(|(_, url)| url.on_github().is_none()) {
        write.execute(params![id, serde_json::to_string(&RepoLink::Plain { url })?])?;
    }
    Ok(())
}

/// A repository added by its link alone has no checkout, so such a row has an address.
///
/// SQLite can't drop a `NOT NULL` with `ALTER TABLE`, and rebuilding the table under a transaction would break every
/// workspace's reference to it, since foreign keys are on. So this edits the table's definition in place, as SQLite's
/// own procedure does (<https://www.sqlite.org/lang_altertable.html#otheralter>), and raises the schema's version so
/// every connection reads it again.
pub(super) fn without_checkouts(tx: &Transaction<'_>) -> Result<(), StoreError> {
    let version: i64 = tx.pragma_query_value(None, "schema_version", OneValue::read)?;
    tx.pragma_update(None, "writable_schema", true)?;
    let edited = tx.execute(
        "UPDATE sqlite_schema SET sql = replace(sql, 'path TEXT NOT NULL UNIQUE', 'path TEXT UNIQUE')
             WHERE type = 'table' AND name = 'repos' AND sql LIKE '%path TEXT NOT NULL UNIQUE%'",
        [],
    )?;
    tx.pragma_update(None, "writable_schema", false)?;
    if edited != 1 {
        // Only a database changed by hand has another, which is left as it is.
        return Err(rusqlite::Error::InvalidQuery.into());
    }
    tx.pragma_update(None, "schema_version", version + 1)?;
    Ok(())
}
