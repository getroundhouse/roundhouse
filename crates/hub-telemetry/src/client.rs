use duckdb::{Connection, params};
use protocol::client::telemetry::{Batch, Receipt, Signal};
use protocol::model::DeviceId;
use telemetry_sdk::client::{approved_logs, approved_metrics, approved_traces};

use super::columns::Rows;
use super::database::Database;

pub(super) struct Client {
    pub(super) device: DeviceId,
    pub(super) registered: Box<dyn Fn() -> bool + Send>,
}

impl Database {
    pub(super) fn client(&mut self, access: &Client, batch: &Batch, now: i64) -> duckdb::Result<Receipt> {
        let device = access.device.as_str();
        let (signal, approved) = match batch.signal {
            Signal::Logs => ("logs", approved_logs as fn(&[u8]) -> bool),
            Signal::Metrics => ("metrics", approved_metrics as fn(&[u8]) -> bool),
            Signal::Traces => ("traces", approved_traces as fn(&[u8]) -> bool),
        };
        let (previous, duplicate): (u64, bool) = self.connection.query_row(
            "SELECT coalesce(max(batch),0) AS previous, count(*) FILTER (WHERE ? BETWEEN first_batch AND batch) > 0 AS duplicate
             FROM client_batches WHERE device = ? AND producer = ? AND signal = ?",
            params![batch.sequence, device, batch.producer, signal],
            |row| Ok((row.get("previous")?, row.get("duplicate")?)),
        )?;
        if duplicate {
            return Ok(Receipt::Committed);
        }
        if !approved(&batch.otlp) {
            return Ok(Receipt::Rejected);
        }
        let rows = Rows { device, batch, now };
        let db = self.connection.transaction()?;
        let added = match batch.signal {
            Signal::Logs => rows.logs(&db)?,
            Signal::Metrics => rows.metrics(&db)?,
            Signal::Traces => rows.traces(&db)?,
        };
        let Some(added) = added else { return Ok(Receipt::Rejected) };
        let weight = rows.receipt(&db, signal, previous)?;
        let retention = self.retention.after_write(&db, now, batch.signal, weight + added)?;
        if !(access.registered)() {
            return Ok(Receipt::Retry);
        }
        db.commit()?;
        self.retention = retention;
        Ok(Receipt::Committed)
    }
}

impl Rows<'_> {
    fn receipt(&self, db: &Connection, signal: &str, previous: u64) -> duckdb::Result<u64> {
        let b = self.batch;
        // Each range keeps the gap seen when its first batch arrived.
        if previous > 0
            && b.sequence.checked_sub(1) == Some(previous)
            && db.execute(
                "UPDATE client_batches SET batch=?, received_ms=?, age_ms=?
                 WHERE device=? AND producer=? AND signal=? AND batch=?",
                params![b.sequence, self.now, b.age_ms, self.device, b.producer, signal, previous],
            )? > 0
        {
            return Ok(0);
        }
        let missed = b.sequence.saturating_sub(previous).saturating_sub(1);
        let weight = self.weight(16 + signal.len());
        db.execute(
            "INSERT INTO client_batches (device, producer, batch, received_ms, age_ms, weight, signal, missed, first_batch)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![self.device, b.producer, b.sequence, self.now, b.age_ms, weight, signal, missed, b.sequence],
        )?;
        Ok(weight)
    }
}
