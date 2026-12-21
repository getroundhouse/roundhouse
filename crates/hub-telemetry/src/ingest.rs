//! Project the validated OTLP resources into one typed Arrow row per process.

use std::sync::Arc;

use duckdb::arrow::array::{ArrayRef, Float64Array, Int64Array, StringArray, UInt32Array, UInt64Array};
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::{Appender, Error};
use telemetry_sdk::{ProcessRole, ProcessSample, process_samples};

use super::database::Collection;

pub struct Readings(Vec<(i64, ProcessSample)>);

impl Readings {
    /// Worker identity comes from the link. A worker cannot report on behalf of the hub.
    pub fn from_otlp(bytes: &[u8]) -> Option<Self> {
        let points = process_samples(bytes)?;
        points.iter().all(|(_, p)| p.role != ProcessRole::Hub).then_some(Self(points))
    }

    pub(super) fn local(bytes: &[u8]) -> Option<Self> {
        let points = process_samples(bytes)?;
        let [(_, sample)] = points.as_slice() else { return None };
        (sample.role == ProcessRole::Hub).then_some(Self(points))
    }
}

impl Collection {
    pub(super) fn append(&self, appender: &mut Appender<'_>, missed: u64) -> duckdb::Result<u64> {
        let points = &self.points.0;
        let count = points.len();
        let location = self.location.as_ref();
        let samples = || points.iter().map(|(_, sample)| sample);
        let text = |s: Option<&str>| -> ArrayRef { Arc::new(StringArray::from_iter(std::iter::repeat_n(s, count))) };
        let number = |n| -> ArrayRef { Arc::new(UInt64Array::from_value(n, count)) };
        let millis = |ms| -> ArrayRef { Arc::new(Int64Array::from_value(ms, count)) };
        let runs = UInt64Array::from_iter(samples().map(|p| match p.role {
            ProcessRole::Agent { run, .. } => Some(run),
            ProcessRole::Hub | ProcessRole::Worker => None,
        }));
        let clis = UInt32Array::from_iter(samples().map(|p| match p.role {
            ProcessRole::Agent { cli, .. } => Some(cli),
            ProcessRole::Hub | ProcessRole::Worker => None,
        }));
        let roles = StringArray::from_iter_values(samples().map(|p| match p.role {
            ProcessRole::Hub => "hub",
            ProcessRole::Worker => "worker",
            ProcessRole::Agent { .. } => "agent",
        }));
        let weight = self.weight();
        // DuckDB's Arrow appender matches columns by position.
        let rows = RecordBatch::try_from_iter([
            ("source", text(Some(&self.source))),
            ("instance", text(location.map(|l| l.instance.as_str()))),
            ("workspace", text(location.map(|l| l.workspace.as_str()))),
            ("project", text(location.map(|l| l.project.as_str()))),
            ("run_id", Arc::new(runs)),
            ("cli", Arc::new(clis)),
            ("pid", Arc::new(UInt32Array::from_iter_values(samples().map(|p| p.pid)))),
            ("batch", number(self.sequence)),
            ("observed_ns", Arc::new(Int64Array::from_iter_values(points.iter().map(|(ns, _)| *ns)))),
            ("received_ms", millis(self.received_ms)),
            ("age_ms", millis(self.age_ms)),
            ("resident_bytes", Arc::new(UInt64Array::from_iter(samples().map(|p| p.resident_bytes)))),
            ("missed", number(missed)),
            ("weight", number(weight)),
            ("role", Arc::new(roles)),
            (
                "cpu_user_seconds",
                Arc::new(Float64Array::from_iter(samples().map(|p| p.cpu.map(|c| c.0.as_secs_f64())))),
            ),
            (
                "cpu_system_seconds",
                Arc::new(Float64Array::from_iter(samples().map(|p| p.cpu.map(|c| c.1.as_secs_f64())))),
            ),
        ])
        .map_err(|e| Error::ToSqlConversionFailure(Box::new(e)))?;
        appender.append_record_batch(rows)?;
        Ok(weight * u64::try_from(count).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::Target;
    use crate::database::Database;
    use crate::tests::{sample, target};

    const DAY: i64 = 86_400_000;

    fn point(role: ProcessRole, seconds: i64, user_ms: u64, system_ms: u64) -> (i64, ProcessSample) {
        let pid = match role {
            ProcessRole::Agent { run, .. } => u32::try_from(run).unwrap(),
            ProcessRole::Worker => 123,
            ProcessRole::Hub => 321,
        };
        (
            seconds * 1_000_000_000,
            ProcessSample {
                role,
                pid,
                resident_bytes: Some(99),
                cpu: Some((Duration::from_millis(user_ms), Duration::from_millis(system_ms))),
            },
        )
    }

    #[test]
    fn a_replacement_cli_reusing_the_pid_resets_only_its_own_cpu_baseline() {
        let mut db = Database::open(None).unwrap();
        let a = ProcessRole::Agent { run: 7, cli: 1 };
        let b = ProcessRole::Agent { run: 8, cli: 1 };
        let replacement = ProcessRole::Agent { run: 7, cli: 2 };
        let worker = Target { run: None, ..target() };
        let other = Target { run: protocol::model::RunId::new(8).into(), ..target() };
        let record = |seq, points| Collection { points: Readings(points), ..sample(seq, DAY, 0) };
        db.record(&record(1, vec![point(a, 1, 0, 0), point(b, 1, 0, 0), point(ProcessRole::Worker, 1, 0, 0)])).unwrap();
        assert_eq!(db.latest(&target()).unwrap().unwrap().cpu_percent, None);

        db.record(&record(
            3,
            vec![point(b, 3, 2000, 1000), point(replacement, 3, 100, 0), point(ProcessRole::Worker, 3, 250, 250)],
        ))
        .unwrap();
        assert_eq!(db.latest(&target()).unwrap().unwrap().cpu_percent, None);
        assert_eq!(db.latest(&other).unwrap().unwrap().cpu_percent, Some(150.0));
        assert_eq!(db.latest(&worker).unwrap().unwrap().cpu_percent, Some(25.0));

        db.record(&record(2, vec![point(a, 2, 0, 0), point(b, 2, 1000, 0)])).unwrap();
        let latest = db.latest(&target()).unwrap().unwrap();
        assert_eq!((latest.cli, latest.cpu_percent), (Some(2), None));
        assert_eq!(db.latest(&other).unwrap().unwrap().cpu_percent, Some(200.0));
        db.record(&record(4, vec![point(replacement, 4, 100, 0)])).unwrap();
        assert_eq!(db.latest(&target()).unwrap().unwrap().cpu_percent, Some(0.0));
    }

    #[test]
    fn reversed_clocks_and_counter_resets_leave_cpu_unknown_and_memory_available() {
        let mut db = Database::open(None).unwrap();
        let agent = ProcessRole::Agent { run: 7, cli: 1 };
        for (i, (s, user, system)) in
            [(3, 100, 100), (3, 200, 200), (2, 300, 300), (4, 250, 400), (5, 500, 200)].into_iter().enumerate()
        {
            let input = Collection {
                points: Readings(vec![point(agent, s, user, system)]),
                ..sample(u64::try_from(i).unwrap() + 1, DAY, 0)
            };
            db.record(&input).unwrap();
            let latest = db.latest(&target()).unwrap().unwrap();
            assert_eq!((latest.resident_bytes, latest.cpu_percent), (Some(99), None));
        }
    }

    #[test]
    fn a_late_cpu_only_reading_extends_the_minute_without_changing_the_mean_memory() {
        let mut db = Database::open(None).unwrap();
        let role = ProcessRole::Worker;
        let record = |seq, now, reading| Collection { points: Readings(vec![reading]), ..sample(seq, now, 0) };
        db.record(&record(2, DAY, point(role, 4, 1500, 500))).unwrap();
        db.record(&sample(3, 2 * DAY + 1, 100)).unwrap();
        let mut late = point(role, 2, 500, 0);
        late.1.resident_bytes = None;
        db.record(&record(1, 2 * DAY + 2, late)).unwrap();
        db.record(&sample(4, 3 * DAY + 3, 100)).unwrap();

        db.connection
            .query_row(
                "SELECT *, cpu_percent(last_cpu_ns-first_cpu_ns, last_user_seconds-first_user_seconds,
          last_system_seconds-first_system_seconds) AS pct FROM process_metric_minutes WHERE role='worker'",
                [],
                |row| {
                    assert_eq!(row.get::<_, u64>("readings")?, 2);
                    assert_eq!(row.get::<_, u64>("memory_readings")?, 1);
                    assert_eq!(row.get::<_, f64>("mean_bytes")?, 99.0);
                    assert_eq!(row.get::<_, f64>("pct")?, 75.0);
                    Ok(())
                },
            )
            .unwrap();
    }
}
