//! Check on writes. Summarize by producer time, expire by receipt time.
//! The byte allowance counts retained fields before compression.

use duckdb::{Connection, params};
use protocol::client::telemetry::Signal;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
const BUDGET: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Default, Clone, Copy)]
pub(super) struct Retention {
    next_ms: i64,
    metrics: u64,
    logs: u64,
    traces: u64,
}

impl Retention {
    /// The caller installs the new counters only after the transaction commits.
    pub(super) fn after_write(&self, db: &Connection, now: i64, signal: Signal, added: u64) -> duckdb::Result<Self> {
        let mut next = *self;
        match signal {
            Signal::Metrics => next.metrics += added,
            Signal::Logs => next.logs += added,
            Signal::Traces => next.traces += added,
        }
        if now < self.next_ms && next.metrics <= BUDGET && next.logs <= 2 * BUDGET && next.traces <= BUDGET {
            return Ok(next);
        }
        expire(db, now)?;
        next.metrics = trim(db, BUDGET)?;
        next.logs = trim_logs(db, 2 * BUDGET)?;
        next.traces = trim_traces(db, BUDGET, now)?;
        next.next_ms = now + MINUTE;
        Ok(next)
    }
}

fn expire(db: &Connection, now: i64) -> duckdb::Result<()> {
    let before = now - DAY;
    let oldest = now - 30 * DAY;
    db.execute(include_str!("summarize.sql"), [before])?;
    db.execute("DELETE FROM process_metrics WHERE received_ms < ?", [before])?;
    db.execute("DELETE FROM process_metric_minutes WHERE received_ms < ?", [oldest])?;
    db.execute("DELETE FROM metric_gaps WHERE received_ms < ?", [oldest])?;
    db.execute(
        "DELETE FROM client_batches WHERE received_ms < CASE WHEN signal = 'metrics' THEN ? ELSE ? END",
        params![oldest, now - 7 * DAY],
    )?;
    db.execute(
        "DELETE FROM client_logs WHERE received_ms < CASE WHEN severity < 9 THEN ? ELSE ? END",
        params![before, now - 7 * DAY],
    )?;
    db.execute("DELETE FROM client_metrics WHERE received_ms < ?", [oldest])?;
    db.execute("DELETE FROM client_metric_summaries WHERE received_ms < ?", [oldest])?;
    let hour = now - 60 * MINUTE;
    let due = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM client_metrics WHERE received_ms < ?) OR
        EXISTS(SELECT 1 FROM client_metric_summaries WHERE resolution_ms = 1000 AND received_ms < ?) AS due",
        params![hour, before],
        |row| row.get::<_, bool>("due"),
    )?;
    if due {
        db.execute_batch(
            &include_str!("summarize_clients.sql").replace("$1", &hour.to_string()).replace("$2", &before.to_string()),
        )?;
    }
    Ok(())
}

const METRICS: &str = "SELECT received_ms, weight, false AS priority FROM process_metrics UNION ALL
    SELECT received_ms, weight, false FROM metric_gaps UNION ALL
    SELECT received_ms, weight, false FROM process_metric_minutes UNION ALL
    SELECT received_ms, weight, false FROM client_metrics UNION ALL
    SELECT received_ms, weight, false FROM client_metric_summaries UNION ALL
    SELECT received_ms, weight, true FROM client_batches WHERE signal='metrics'";
const LOGS: &str = "SELECT received_ms, weight, severity >= 9 AS priority FROM client_logs UNION ALL
    SELECT received_ms, weight, true FROM client_batches WHERE signal='logs'";
const TRACES: &str = "SELECT received_ms, weight, promoted AS priority FROM trace_totals UNION ALL
    SELECT received_ms, weight, true FROM client_batches WHERE signal='traces'";

fn total(db: &Connection, rows: &str) -> duckdb::Result<u64> {
    db.query_row(&format!("SELECT coalesce(sum(weight),0)::UBIGINT AS bytes FROM ({rows})"), [], |row| row.get("bytes"))
}

/// Drop complete receipt minutes under pressure. Leave room for subsequent
/// writes so a full bucket doesn't repeat the scan on every collection.
fn cutoffs(db: &Connection, signal: &str, rows: &str, budget: u64) -> duckdb::Result<(i64, i64)> {
    let (routine, important): (i64, i64) = db.query_row(
        &format!(
            "WITH minutes AS (
             SELECT priority, received_ms // 60000 AS minute_id, sum(weight) AS bytes FROM ({rows}) GROUP BY ALL
         ), newest AS (
             SELECT priority, minute_id, sum(bytes) OVER (ORDER BY priority DESC, minute_id DESC) AS kept FROM minutes
         ) SELECT coalesce((max(minute_id) FILTER (WHERE NOT priority) + 1) * 60000, 0) AS routine,
                  coalesce((max(minute_id) FILTER (WHERE priority) + 1) * 60000, 0) AS important
             FROM newest WHERE kept > ?"
        ),
        params![budget - budget / 100],
        |row| Ok((row.get("routine")?, row.get("important")?)),
    )?;
    db.execute(
        "INSERT INTO telemetry_cutoffs AS kept VALUES (?, ?, ?)
                ON CONFLICT (signal) DO UPDATE SET
                    routine_before_ms = greatest(kept.routine_before_ms, excluded.routine_before_ms),
                    important_before_ms = greatest(kept.important_before_ms, excluded.important_before_ms)",
        params![signal, routine, important],
    )?;
    db.execute("DELETE FROM client_batches WHERE signal=? AND received_ms < ?", params![signal, important])?;
    Ok((routine, important))
}

pub(super) fn trim(db: &Connection, budget: u64) -> duckdb::Result<u64> {
    let bytes = total(db, METRICS)?;
    if bytes <= budget {
        return Ok(bytes);
    }
    let (cutoff, _) = cutoffs(db, "metrics", METRICS, budget)?;
    for table in
        ["process_metric_minutes", "metric_gaps", "process_metrics", "client_metrics", "client_metric_summaries"]
    {
        db.execute(&format!("DELETE FROM {table} WHERE received_ms < ?"), [cutoff])?;
    }
    total(db, METRICS)
}

pub(super) fn trim_logs(db: &Connection, budget: u64) -> duckdb::Result<u64> {
    let bytes = total(db, LOGS)?;
    if bytes <= budget {
        return Ok(bytes);
    }
    let (debug, info) = cutoffs(db, "logs", LOGS, budget)?;
    db.execute(
        "DELETE FROM client_logs WHERE received_ms < CASE WHEN severity < 9 THEN ? ELSE ? END",
        params![debug, info],
    )?;
    total(db, LOGS)
}

pub(super) fn trim_traces(db: &Connection, budget: u64, now: i64) -> duckdb::Result<u64> {
    db.execute_batch(
        "CREATE TEMP TABLE trace_totals AS
        SELECT device,producer,trace_id,max(received_ms) AS received_ms,
               bool_or(promoted) AS promoted,sum(weight) AS weight
        FROM (SELECT device,producer,trace_id,received_ms,promoted,weight FROM client_spans UNION ALL
              SELECT device,producer,trace_id,received_ms,false,weight FROM client_span_events) GROUP BY ALL",
    )?;
    discard_traces(db, now - DAY, now - 7 * DAY)?;
    let mut bytes = total(db, TRACES)?;
    if bytes > budget {
        let (routine, important) = cutoffs(db, "traces", TRACES, budget)?;
        discard_traces(db, routine, important)?;
        bytes = total(db, TRACES)?;
    }
    db.execute_batch("DROP TABLE trace_totals")?;
    Ok(bytes)
}

fn discard_traces(db: &Connection, routine: i64, important: i64) -> duckdb::Result<()> {
    let limits = params![important, routine];
    for table in ["client_spans", "client_span_events"] {
        db.execute(
            &format!(
                "DELETE FROM {table} USING trace_totals t
            WHERE {table}.device=t.device AND {table}.producer=t.producer AND {table}.trace_id=t.trace_id
            AND t.received_ms < CASE WHEN t.promoted THEN ? ELSE ? END"
            ),
            limits,
        )?;
    }
    db.execute("DELETE FROM trace_totals WHERE received_ms < CASE WHEN promoted THEN ? ELSE ? END", limits)?;
    Ok(())
}
