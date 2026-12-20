//! Check on writes. Summarize by producer time, expire by receipt time.
//! The byte allowance counts retained fields before compression.

use duckdb::{Connection, params};

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const BUDGET: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Retention {
    next_ms: i64,
    bytes: u64,
}

impl Retention {
    /// The caller installs the new counters only after the transaction commits.
    pub(super) fn after_write(&self, db: &Connection, now: i64, added: u64) -> duckdb::Result<Self> {
        let bytes = self.bytes + added;
        if now < self.next_ms && bytes <= BUDGET {
            return Ok(Self { next_ms: self.next_ms, bytes });
        }
        let before = now - DAY;
        db.execute(include_str!("summarize.sql"), [before])?;
        db.execute("DELETE FROM agent_memory WHERE received_ms < ?", [before])?;
        db.execute("DELETE FROM agent_memory_minutes WHERE received_ms < ?", [now - 30 * DAY])?;
        db.execute("DELETE FROM metric_gaps WHERE received_ms < ?", [now - 30 * DAY])?;
        let bytes = trim(db, BUDGET)?;
        Ok(Self { next_ms: now + MINUTE, bytes })
    }
}

fn total(db: &Connection) -> duckdb::Result<u64> {
    db.query_row(
        "SELECT CAST(coalesce((SELECT sum(weight) FROM agent_memory), 0) +
                     coalesce((SELECT sum(weight) FROM metric_gaps), 0) +
                     coalesce((SELECT sum(weight) FROM agent_memory_minutes), 0) AS UBIGINT) AS bytes",
        [],
        |row| row.get("bytes"),
    )
}

/// Drop complete receipt minutes under pressure. Leave room for subsequent
/// writes so a full bucket doesn't repeat the scan on every collection.
pub(super) fn trim(db: &Connection, budget: u64) -> duckdb::Result<u64> {
    let bytes = total(db)?;
    if bytes <= budget {
        return Ok(bytes);
    }
    let cutoff: i64 = db.query_row(
        "WITH minutes AS (
             SELECT received_ms // 60000 AS minute_id, sum(weight) AS bytes FROM (
                 SELECT received_ms, weight FROM agent_memory UNION ALL
                 SELECT received_ms, weight FROM metric_gaps UNION ALL
                 SELECT received_ms, weight FROM agent_memory_minutes
             ) GROUP BY minute_id
         ), newest AS (
             SELECT minute_id, sum(bytes) OVER (ORDER BY minute_id DESC) AS kept FROM minutes
         ) SELECT (max(minute_id) + 1) * 60000 AS cutoff FROM newest WHERE kept > ?",
        params![budget - budget / 100],
        |row| row.get("cutoff"),
    )?;
    db.execute("DELETE FROM agent_memory_minutes WHERE received_ms < ?", [cutoff])?;
    db.execute("DELETE FROM metric_gaps WHERE received_ms < ?", [cutoff])?;
    db.execute("DELETE FROM agent_memory WHERE received_ms < ?", [cutoff])?;
    total(db)
}
