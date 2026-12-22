use std::collections::{HashMap, HashSet};
use std::path::Path;

use duckdb::{Config, Connection, OptionalExt as _, params};
use protocol::model::{InstanceId, ProjectId, RunId, WorkspaceId};
use protocol::worker::metrics::Dropped;

use super::ingest::Readings;
use super::retention::Retention;

pub struct Location {
    pub instance: InstanceId,
    pub workspace: WorkspaceId,
    pub project: ProjectId,
}

/// The admitted link identifies a worker and its location. A hub reports only on itself.
pub struct Collection {
    pub source: String,
    pub location: Option<Location>,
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
    pub run: Option<RunId>,
}

#[derive(Debug, PartialEq)]
pub struct Latest {
    pub pid: u32,
    pub cli: Option<u32>,
    pub resident_bytes: Option<u64>,
    pub cpu_user_seconds: Option<f64>,
    pub cpu_system_seconds: Option<f64>,
    pub cpu_percent: Option<f64>,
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
        let mut connection = if let Some(dir) = dir {
            private_files::create_dir_all(dir).map_err(|_| duckdb::Error::InvalidPath(dir.into()))?;
            Connection::open_with_flags(dir.join("telemetry.duckdb"), config)?
        } else {
            Connection::open_in_memory_with_flags(config)?
        };
        connection.execute_batch("SET lock_configuration = true")?;
        let upgrade = connection.query_row(
            "SELECT EXISTS(FROM duckdb_tables() WHERE table_name = 'agent_memory') AS old",
            [],
            |row| row.get::<_, bool>("old"),
        )?;
        let tx = connection.transaction()?;
        if upgrade {
            tx.execute_batch(include_str!("upgrade_processes.sql"))?;
        }
        tx.execute_batch(include_str!("schema.sql"))?;
        if upgrade {
            tx.execute_batch(
                "INSERT INTO process_metric_minutes
                 SELECT *, 'agent', readings, NULL, NULL, NULL, NULL, NULL, NULL FROM agent_memory_minutes;
                 DROP TABLE agent_memory_minutes;",
            )?;
        }
        tx.commit()?;
        connection.execute_batch(include_str!("cpu.sql"))?;
        Ok(Self { connection, retention: Retention::default(), last: HashMap::new() })
    }

    /// None for a duplicate. After reconnect or a gap, consult the retained
    /// rows so a late batch can still fill in its own observations.
    fn previous(&self, input: &Collection) -> duckdb::Result<Option<u64>> {
        if let Some(&last) = self.last.get(&input.source) {
            match input.sequence.cmp(&last) {
                std::cmp::Ordering::Greater => return Ok(Some(last)),
                std::cmp::Ordering::Equal => return Ok(None),
                std::cmp::Ordering::Less => {}
            }
        }
        self.connection.query_row(
            "SELECT coalesce(max(batch), 0) AS previous, count(*) FILTER (WHERE batch = ?) > 0 AS duplicate
             FROM (
                 SELECT batch FROM process_metrics WHERE source = ?
                 UNION ALL
                 SELECT last_batch AS batch FROM process_metric_minutes WHERE source = ?
             )",
            params![input.sequence, input.source, input.source],
            |row| Ok((!row.get::<_, bool>("duplicate")?).then_some(row.get("previous")?)),
        )
    }

    pub(super) fn record_all<'a>(&mut self, inputs: impl Iterator<Item = &'a Collection>) -> duckdb::Result<()> {
        // A redial can repeat an unacknowledged batch while it is still waiting to commit.
        let mut seen = HashSet::new();
        let mut latest = HashMap::new();
        let mut accepted = Vec::new();
        let mut now = i64::MIN;
        for input in inputs {
            if !seen.insert((&input.source, input.sequence)) {
                continue;
            }
            let Some(previous) = self.previous(input)? else { continue };
            let last = latest.entry(&input.source).or_insert(previous);
            let missed = input.sequence.saturating_sub(*last).saturating_sub(1);
            *last = (*last).max(input.sequence);
            now = now.max(input.received_ms);
            accepted.push((input, missed));
        }
        if accepted.is_empty() {
            return Ok(());
        }
        let db = self.connection.transaction()?;
        let mut added = 0;
        {
            let mut appender = db.appender("process_metrics")?;
            for (input, missed) in accepted {
                added += input.record_gap(&db, missed)? + input.append(&mut appender, missed)?;
            }
            appender.flush()?;
        }
        let retention = self.retention.after_write(&db, now, protocol::client::telemetry::Signal::Metrics, added)?;
        db.commit()?;
        self.retention = retention;
        if self.last.len() + latest.len() > 4096 {
            self.last.clear();
        }
        self.last.extend(latest.into_iter().map(|(source, sequence)| (source.clone(), sequence)));
        Ok(())
    }

    pub(super) fn latest(&self, target: &Target) -> duckdb::Result<Option<Latest>> {
        let role = if target.run.is_some() { "agent" } else { "worker" };
        self.latest_for(&target.worker, role, Some(target))
    }

    pub(super) fn latest_hub(&self, source: &str) -> duckdb::Result<Option<Latest>> {
        self.latest_for(source, "hub", None)
    }

    fn latest_for(&self, source: &str, role: &str, target: Option<&Target>) -> duckdb::Result<Option<Latest>> {
        self.connection
            .query_row(
                include_str!("latest.sql"),
                params![
                    source,
                    role,
                    target.map(|t| t.instance.as_str()),
                    target.map(|t| t.workspace.as_str()),
                    target.and_then(|t| t.run).map(RunId::get),
                ],
                |row| {
                    Ok(Latest {
                        pid: row.get("pid")?,
                        cli: row.get("cli")?,
                        resident_bytes: row.get("resident_bytes")?,
                        cpu_user_seconds: row.get("cpu_user_seconds")?,
                        cpu_system_seconds: row.get("cpu_system_seconds")?,
                        cpu_percent: row.get("cpu_percent")?,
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
    /// A batch can expire at the worker after it's stored but before its receipt arrives. Only
    /// attribute losses if the worker's report agrees with the stored gap.
    fn record_gap(&self, db: &Connection, missed: u64) -> duckdb::Result<u64> {
        let (Some(loss), Some(location)) = (self.dropped, &self.location) else { return Ok(0) };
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
                self.source,
                location.instance.as_str(),
                location.workspace.as_str(),
                location.project.as_str(),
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

    /// Count the widest role and both CPU counters even when a field is absent.
    pub(super) fn weight(&self) -> u64 {
        let text = self.source.len()
            + self
                .location
                .as_ref()
                .map_or(0, |l| l.instance.as_str().len() + l.workspace.as_str().len() + l.project.as_str().len());
        94 + u64::try_from(text).unwrap_or_default()
    }
}
