use std::sync::Arc;

use rusqlite::{Connection, TransactionBehavior, params};
use serde::Serialize;
use tracing::warn;

use super::keys::{Facet, Subject};
use crate::cache_file::{CacheFile, Part, drop_named};
use crate::store::columns::{ByColumn, Columns, OneValue, columns};

/// Another is emptied, and the cache read from GitHub again, rather than migrated. Raise it with any change to the
/// table, or to the form of what's written in `said`.
pub(super) const VERSION: i64 = 7;

pub(super) struct GithubFile(Arc<CacheFile>);

pub(super) struct Row {
    pub(super) subject: Subject,
    pub(super) facet: Facet,
    pub(super) said: String,
    pub(super) read_at_ms: i64,
}

impl Row {
    pub(super) fn new<T: Serialize>(subject: Subject, facet: Facet, said: &T, read_at_ms: i64) -> Option<Self> {
        let said = serde_json::to_string(said)
            .inspect_err(|error| {
                warn!(
                    name: "github_cache.facet_unencoded",
                    %error,
                    "Couldn't encode a GitHub cache entry"
                );
            })
            .ok()?;
        Some(Self { subject, facet, said, read_at_ms })
    }
}

columns! {
    struct FacetColumns {
        repository, subject, facet, said, read_at_ms,
    }
}

pub(crate) static PART: Part = Part { name: "GitHub's cache", prepare, empty };

fn prepare(conn: &mut Connection) -> rusqlite::Result<()> {
    let version: i64 = conn.pragma_query_value(None, "user_version", OneValue::read)?;
    if version != VERSION {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute_batch(&format!(
            "DROP TABLE IF EXISTS facets;
             CREATE TABLE facets (
                 repository TEXT NOT NULL,
                 subject TEXT NOT NULL,
                 facet TEXT NOT NULL,
                 said TEXT NOT NULL,
                 read_at_ms INTEGER NOT NULL,
                 PRIMARY KEY (repository, subject, facet)
             ) WITHOUT ROWID;
             PRAGMA user_version = {VERSION};"
        ))?;
        tx.commit()?;
    }
    Ok(())
}

fn empty(conn: &Connection) -> rusqlite::Result<()> {
    drop_named(conn, ["facets"])?;
    conn.pragma_update(None, "user_version", 0)
}

impl GithubFile {
    pub(super) fn new(file: Arc<CacheFile>) -> Self {
        Self(file)
    }

    /// Returns the rows read at or after `since_ms`, once it has deleted the rest. A row it can't read is left out.
    pub(super) fn load(&self, since_ms: i64) -> rusqlite::Result<Vec<Row>> {
        let rows = self.0.with(&PART, |conn| {
            conn.execute("DELETE FROM facets WHERE read_at_ms < ?", [since_ms])?;
            let mut statement = conn.prepare(&format!("SELECT {} FROM facets", FacetColumns::LIST))?;
            let c = FacetColumns::at(0);
            let rows = statement.query_map([], |row| {
                let subject = Subject::from_kept(row.at(c.repository)?, &row.at::<String>(c.subject)?);
                let facet = Facet::named(&row.at::<String>(c.facet)?);
                let (said, read_at_ms) = (row.at(c.said)?, row.at(c.read_at_ms)?);
                Ok(subject.zip(facet).map(|(subject, facet)| Row { subject, facet, said, read_at_ms }))
            })?;
            rows.filter_map(Result::transpose).collect()
        })?;
        Ok(rows.unwrap_or_default())
    }

    /// Apply one accepted update, including its expirations, in a single transaction.
    pub(super) fn keep(&self, forgotten: &[(Subject, Facet)], rows: &[Row]) -> rusqlite::Result<()> {
        self.0.with(&PART, |conn| {
            let tx = conn.transaction()?;
            for (subject, facet) in forgotten {
                tx.execute(
                    "DELETE FROM facets WHERE repository = ?1 AND subject = ?2 AND facet = ?3",
                    params![subject.repository(), subject.key(), facet.name()],
                )?;
            }
            for row in rows {
                tx.execute(
                    "INSERT INTO facets (repository, subject, facet, said, read_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT (repository, subject, facet) DO UPDATE SET said = excluded.said,
                             read_at_ms = excluded.read_at_ms",
                    params![row.subject.repository(), row.subject.key(), row.facet.name(), row.said, row.read_at_ms],
                )?;
            }
            tx.commit()
        })?;
        Ok(())
    }
}
