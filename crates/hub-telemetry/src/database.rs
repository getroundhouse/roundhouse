use std::collections::HashMap;
use std::path::Path;

use duckdb::{Config, Connection, OptionalExt as _, params};
use protocol::model::{InstanceId, ProjectId, RunId, WorkspaceId};
use protocol::worker::metrics::Dropped;

use super::ingest::Readings;
use super::retention::Retention;

/// The admitted link identifies the source. Run and process identifiers are worker reports.
pub struct Collection {
    pub worker: String,
    pub instance: InstanceId,
    pub workspace: WorkspaceId,
    pub project: ProjectId,
    pub sequence: u64,
    pub dropped: Option<Dropped>,
    pub received_ms: i64,
    pub age_ms: i64,
    pub points: Readings,
}

pub struct Target {
    pub worker: String,
    pub instance: InstanceId,
    pub workspace: WorkspaceId,
    pub run: RunId,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Latest {
    pub pid: u32,
    pub cli: u32,
    pub resident_bytes: u64,
    pub observed_ms: i64,
    pub received_ms: i64,
    pub age_ms: i64,
    pub missed_batches: u64,
    pub dropped: Option<Dropped>,
}

pub(super) struct Database {
    pub(super) connection: Connection,
    pub(super) retention: Retention,
    /// Avoid reading history on every one-second collection. Only the
    /// writer touches this cache, and only after committing the batch.
    last: HashMap<String, u64>,
}

impl Database {
    pub(super) fn open(dir: Option<&Path>) -> duckdb::Result<Self> {
        let config = Config::default()
            .threads(1)?
            .max_memory("256MB")?
            .enable_external_access(false)?
            .with("autoinstall_known_extensions", "false")?
            .with("autoload_known_extensions", "false")?
            .with("allow_extension_repositories", "forbidden")?
            .with("allow_community_extensions", "false")?
            .with("allow_unsigned_extensions", "false")?
            .with("allow_persistent_secrets", "false")?
            .with("max_temp_directory_size", "0B")?;
        let connection = if let Some(dir) = dir {
            private_files::create_dir_all(dir).map_err(|_| duckdb::Error::InvalidPath(dir.into()))?;
            Connection::open_with_flags(dir.join("telemetry.duckdb"), config)?
        } else {
            Connection::open_in_memory_with_flags(config)?
        };
        connection.execute_batch("SET lock_configuration = true")?;
        connection.execute_batch(include_str!("schema.sql"))?;
        Ok(Self { connection, retention: Retention::default(), last: HashMap::new() })
    }

    /// None for a duplicate. After reconnect or a gap, consult the retained
    /// rows so a late batch can still fill in its own observations.
    fn previous(&self, input: &Collection) -> duckdb::Result<Option<u64>> {
        if let Some(&last) = self.last.get(&input.worker) {
            match input.sequence.cmp(&last) {
                std::cmp::Ordering::Greater => return Ok(Some(last)),
                std::cmp::Ordering::Equal => return Ok(None),
                std::cmp::Ordering::Less => {}
            }
        }
        self.connection.query_row(
            "SELECT coalesce(max(batch), 0) AS previous, count(*) FILTER (WHERE batch = ?) > 0 AS duplicate
             FROM (
                 SELECT batch FROM agent_memory WHERE worker = ?
                 UNION ALL
                 SELECT last_batch AS batch FROM agent_memory_minutes WHERE worker = ?
             )",
            params![input.sequence, input.worker, input.worker],
            |row| Ok((!row.get::<_, bool>("duplicate")?).then_some(row.get("previous")?)),
        )
    }

    pub(super) fn record(&mut self, input: &Collection) -> duckdb::Result<()> {
        let Some(previous) = self.previous(input)? else { return Ok(()) };
        let db = self.connection.transaction()?;
        let missed = input.sequence.saturating_sub(previous).saturating_sub(1);
        let added = input.record_gap(&db, missed)? + input.append(&db, missed)?;
        let retention =
            self.retention.after_write(&db, input.received_ms, protocol::client::telemetry::Signal::Metrics, added)?;
        db.commit()?;
        self.retention = retention;
        if self.last.len() >= 4096 {
            self.last.clear();
        }
        self.last.insert(input.worker.clone(), previous.max(input.sequence));
        Ok(())
    }

    pub(super) fn latest(&self, target: &Target) -> duckdb::Result<Option<Latest>> {
        self.connection
            .query_row(
                "WITH point AS (
                    SELECT worker, batch, pid, cli, resident_bytes, observed_ns, received_ms, age_ms, missed
                    FROM agent_memory WHERE run_id = ? AND workspace = ? AND instance = ? AND worker = ?
                    ORDER BY batch DESC LIMIT 1
                ) SELECT point.*, expired, evicted, rejected, dropped_bytes, oldest_age_ms, newest_age_ms
                  FROM point LEFT JOIN metric_gaps USING (worker, batch)",
                params![target.run.get(), target.workspace.as_str(), target.instance.as_str(), target.worker],
                |row| {
                    Ok(Latest {
                        pid: row.get("pid")?,
                        cli: row.get("cli")?,
                        resident_bytes: row.get("resident_bytes")?,
                        observed_ms: row.get::<_, i64>("observed_ns")? / 1_000_000,
                        received_ms: row.get("received_ms")?,
                        age_ms: row.get("age_ms")?,
                        missed_batches: row.get("missed")?,
                        dropped: match row.get("dropped_bytes")? {
                            None => None,
                            Some(bytes) => Some(Dropped {
                                expired: row.get("expired")?,
                                evicted: row.get("evicted")?,
                                rejected: row.get("rejected")?,
                                bytes,
                                oldest_age_ms: row.get("oldest_age_ms")?,
                                newest_age_ms: row.get("newest_age_ms")?,
                            }),
                        },
                    })
                },
            )
            .optional()
    }
}

impl Collection {
    /// An in-flight batch can expire just as its receipt is lost. Only
    /// attribute losses if the worker's report agrees with the stored gap.
    fn record_gap(&self, db: &Connection, missed: u64) -> duckdb::Result<u64> {
        let Some(loss) = self.dropped else { return Ok(0) };
        if missed == 0
            || loss.expired.checked_add(loss.evicted).and_then(|n| n.checked_add(loss.rejected)) != Some(missed)
            || loss.oldest_age_ms < loss.newest_age_ms
            || loss.newest_age_ms < self.age_ms.cast_unsigned()
        {
            return Ok(0);
        }
        let weight = self.weight();
        db.execute(
            "INSERT INTO metric_gaps VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                self.worker,
                self.instance.as_str(),
                self.workspace.as_str(),
                self.project.as_str(),
                self.sequence,
                self.received_ms,
                loss.expired,
                loss.evicted,
                loss.rejected,
                loss.bytes,
                loss.oldest_age_ms,
                loss.newest_age_ms,
                weight,
            ],
        )?;
        Ok(weight)
    }

    /// Both raw readings and gaps use 72 bytes of fixed-width fields.
    pub(super) fn weight(&self) -> u64 {
        let text = self.worker.len()
            + self.instance.as_str().len()
            + self.workspace.as_str().len()
            + self.project.as_str().len();
        72 + u64::try_from(text).unwrap_or_default()
    }
}
