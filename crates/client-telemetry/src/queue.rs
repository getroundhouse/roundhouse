use std::collections::HashSet;
use std::path::Path;

use protocol::client::telemetry::{Batch, KEEP_MS, Receipt, Signal};
use protocol::model::HubKey;
use rusqlite::{Connection, OptionalExtension, Result, Row, params};
use uuid::Uuid;

use super::delivery::Target;

pub(super) struct Queue {
    db: Connection,
    producer: String,
}

pub(super) struct Next {
    pub id: i64,
    pub batch: Batch,
}

impl Queue {
    pub(super) fn open(directory: &Path) -> Result<Self> {
        Self::initialize(Connection::open(directory.join("delivery-v1.sqlite"))?)
    }

    pub(super) fn initialize(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA secure_delete=ON;
             CREATE TABLE IF NOT EXISTS batches(
               id INTEGER PRIMARY KEY AUTOINCREMENT, producer TEXT, signal TEXT, at_ms INTEGER, otlp BLOB
             );
             CREATE INDEX IF NOT EXISTS oldest ON batches(signal,id);
             CREATE INDEX IF NOT EXISTS expiry ON batches(at_ms);
             CREATE TABLE IF NOT EXISTS usage(signal TEXT PRIMARY KEY, bytes INTEGER);
             CREATE TRIGGER IF NOT EXISTS charge AFTER INSERT ON batches BEGIN
               INSERT INTO usage VALUES(new.signal,length(new.otlp))
               ON CONFLICT DO UPDATE SET bytes=bytes+excluded.bytes;
             END;
             CREATE TRIGGER IF NOT EXISTS refund AFTER DELETE ON batches BEGIN
               UPDATE usage SET bytes=bytes-length(old.otlp) WHERE signal=old.signal;
             END;
             CREATE TABLE IF NOT EXISTS pending(
               hub TEXT, id INTEGER, signal TEXT, sequence INTEGER,
               PRIMARY KEY(hub,id)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS stream ON pending(hub,signal,id);
             CREATE INDEX IF NOT EXISTS destinations ON pending(id);
             CREATE TRIGGER IF NOT EXISTS release AFTER DELETE ON pending
             WHEN NOT EXISTS (SELECT 1 FROM pending WHERE id=old.id)
             BEGIN DELETE FROM batches WHERE id=old.id; END;",
        )?;
        Ok(Self { db, producer: Uuid::new_v4().to_string() })
    }

    pub(super) fn retain(&mut self, paired: &HashSet<HubKey>) -> Result<()> {
        let tx = self.db.transaction()?;
        let mut hubs = tx.prepare("SELECT DISTINCT hub FROM pending")?;
        let stored = hubs.query_map([], |row| field::<String>(row, "hub"))?.collect::<Result<Vec<_>>>()?;
        drop(hubs);
        for hub in stored {
            if !paired.contains(&HubKey::from(hub.clone())) {
                tx.execute("DELETE FROM pending WHERE hub=?1", [&hub])?;
            }
        }
        tx.commit()
    }

    pub(super) fn save(&mut self, targets: &[Target], signal: Signal, bytes: &[u8], at: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        let (name, limit) = policy(signal);
        tx.execute(
            "INSERT INTO batches(producer,signal,at_ms,otlp) VALUES(?,?,?,?)",
            params![self.producer, name, at, bytes],
        )?;
        let id = tx.last_insert_rowid();
        for target in targets {
            tx.execute(
                "INSERT INTO pending (hub, id, signal, sequence) VALUES (?,?,?,?)",
                params![target.hub.as_str(), id, name, target.sequence],
            )?;
            if target.overflow.count > 0 {
                tracing::warn!(
                    name: "telemetry.overflow",
                    ?signal, batches=target.overflow.count, bytes=target.overflow.bytes,
                    "Dropped telemetry before storage"
                );
            }
        }
        let mut size: usize = tx.query_row("SELECT bytes FROM usage WHERE signal=?", [name], |r| field(r, "bytes"))?;
        let mut evicted = 0;
        while size > limit {
            let (oldest, removed): (i64, usize) = tx.query_row(
                "SELECT id,length(otlp) AS bytes FROM batches WHERE signal=? ORDER BY id LIMIT 1",
                [name],
                |r| Ok((field(r, "id")?, field(r, "bytes")?)),
            )?;
            tx.execute("DELETE FROM pending WHERE id=?", [oldest])?;
            size -= removed;
            evicted += 1;
        }
        tx.commit()?;
        if evicted > 0 {
            tracing::warn!(name: "telemetry.evicted", ?signal, batches=evicted, "Removed oldest telemetry batches");
        }
        Ok(())
    }

    pub(super) fn expire(&mut self, now: i64) -> Result<Option<i64>> {
        let tx = self.db.transaction()?;
        let mut expired = 0;
        let next = loop {
            let first: Option<(i64, i64)> = tx
                .query_row("SELECT id,at_ms FROM batches ORDER BY at_ms LIMIT 1", [], |r| {
                    Ok((field(r, "id")?, field(r, "at_ms")?))
                })
                .optional()?;
            let Some((id, at)) = first else { break None };
            if at > now - KEEP_MS {
                break Some(at + KEEP_MS);
            }
            tx.execute("DELETE FROM pending WHERE id=?", [id])?;
            expired += 1;
        };
        tx.commit()?;
        if expired > 0 {
            tracing::warn!(name: "telemetry.expired", batches=expired, "Expired unsent telemetry");
        }
        Ok(next)
    }

    pub(super) fn next(&self, hub: &HubKey, signal: Signal, now: i64) -> Result<Option<Next>> {
        self.db
            .query_row(
                "SELECT b.id,b.producer,b.at_ms,b.otlp,p.sequence
                 FROM pending p JOIN batches b USING(id)
                 WHERE p.hub=? AND p.signal=? ORDER BY p.id LIMIT 1",
                params![hub.as_str(), policy(signal).0],
                |r| {
                    let at = field(r, "at_ms")?;
                    Ok(Next {
                        id: field(r, "id")?,
                        batch: Batch {
                            producer: field(r, "producer")?,
                            sequence: field(r, "sequence")?,
                            signal,
                            age_ms: u64::try_from(now.saturating_sub(at)).unwrap_or_default(),
                            otlp: field::<Vec<u8>>(r, "otlp")?.into(),
                        },
                    })
                },
            )
            .optional()
    }

    pub(super) fn acknowledge(&self, hub: &HubKey, id: i64, receipt: &Receipt) -> Result<()> {
        match receipt {
            Receipt::Retry => (),
            Receipt::Committed | Receipt::Rejected => {
                self.db.execute("DELETE FROM pending WHERE hub=? AND id=?", params![hub.as_str(), id])?;
            }
        }
        Ok(())
    }
}

fn policy(signal: Signal) -> (&'static str, usize) {
    match signal {
        Signal::Metrics => ("metrics", 5 * 1024 * 1024),
        Signal::Logs => ("logs", 10 * 1024 * 1024),
        Signal::Traces => ("traces", 5 * 1024 * 1024),
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "The device queue names each column and cannot depend on the hub's store"
)]
fn field<T: rusqlite::types::FromSql>(row: &Row<'_>, name: &str) -> Result<T> {
    row.get(name)
}
