//! The projects the hub has, since the floor.

use protocol::model::{RepoLink, RepoUrl};
use rusqlite::{Transaction, params};

use crate::store::{ByColumn, Columns, StoreError, columns};

/// Whether a push from each checkout went round the git credential workers are given, which nothing has read or written
/// since the hub left GitHub to the machine on the local provider. A hub that did can't open a database this has run
/// on, since a hub refuses one from a newer build, so nothing is carried.
pub(super) const PUSH_AROUND_DROPPED: &str = r"
    ALTER TABLE repos DROP COLUMN push_around;
";

columns! {
    /// The columns [`links`] reads of each repository.
    struct AddressColumns { id, url }
}

/// Each repository's link to its repository on a host, as JSON, which moves its revision as it changes. A repository
/// whose address a worker read before is linked by it at once where it isn't on github.com, as every such address is,
/// and one on github.com is left to the hub, which asks GitHub which repository it names as it starts. Linking one
/// moves its revision, so a client hears it.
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
    // An address that can't be one, which only a database changed by hand holds, is left for the hub to refuse as
    // it reads the row.
    let plain = rows.into_iter().filter_map(|(id, url)| Some((id, RepoUrl::try_from(url).ok()?)));
    for (id, url) in plain.filter(|(_, url)| url.on_github().is_none()) {
        write.execute(params![id, serde_json::to_string(&RepoLink::Plain { url })?])?;
    }
    Ok(())
}
