//! Project OTLP directly to the columns we store. The link supplies the
//! worker, workspace and project. Only the hub can attach a session ID.

use std::collections::HashMap;
use std::sync::Arc;

use duckdb::arrow::array::{Array as _, ArrayRef, BooleanArray, Int64Array, StringArray, UInt32Array, UInt64Array};
use duckdb::arrow::compute::{cast, filter};
use duckdb::arrow::datatypes::DataType;
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::{Connection, Error};
use otlp2records::{InputFormat, MetricShape, TransformOptions, Transformer};
use protocol::model::{RunId, SessionId};

use super::database::Collection;

/// Only verified session IDs and numeric columns reach the writer queue.
pub(crate) struct Readings {
    pub(crate) unmatched: bool,
    sessions: Arc<StringArray>,
    runs: ArrayRef,
    clis: ArrayRef,
    pids: ArrayRef,
    observed_ns: ArrayRef,
    resident_bytes: ArrayRef,
}

impl Readings {
    pub(crate) fn from_otlp(bytes: &[u8], runs: &HashMap<RunId, SessionId>) -> Option<Self> {
        // Check identities before conversion. otlp2records takes bytes, so
        // this costs a second protobuf pass over at most 64 KiB.
        let processes = telemetry::memory_processes(bytes)?;
        let sums = project(bytes, MetricShape::Sum, &["time_unix_nano", "int_value"])?;
        if sums.num_rows() != processes.len() {
            return None;
        }
        let sessions: Vec<_> = processes.iter().map(|p| runs.get(&RunId::new(p.run))).collect();
        let keep = BooleanArray::from_iter(sessions.iter().map(|s| Some(s.is_some())));
        let unmatched = keep.false_count() != 0;
        let selected = |name: &str, kind| {
            let column = cast(sums.column_by_name(name)?, &kind).ok()?;
            // A missing integer, a double or a negative byte count must
            // never become a zero. Safe Arrow casts put nulls in their place.
            if column.null_count() != 0 {
                return None;
            }
            if unmatched { filter(&column, &keep).ok() } else { Some(column) }
        };
        let agents = processes.iter().zip(&sessions).filter_map(|(p, s)| s.map(|_| p));
        Some(Self {
            unmatched,
            sessions: Arc::new(StringArray::from_iter_values(sessions.iter().flatten().map(|s| s.as_str()))),
            runs: Arc::new(UInt64Array::from_iter_values(agents.clone().map(|p| p.run))),
            clis: Arc::new(UInt32Array::from_iter_values(agents.clone().map(|p| p.cli))),
            pids: Arc::new(UInt32Array::from_iter_values(agents.map(|p| p.pid))),
            // DuckDB timestamps can round to microseconds. Keep integer nanoseconds.
            observed_ns: selected("time_unix_nano", DataType::Int64)?,
            resident_bytes: selected("int_value", DataType::UInt64)?,
        })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }
}

/// Select by name in the shape’s schema to skip building JSON columns for worker attributes.
fn project(bytes: &[u8], shape: MetricShape, names: &[&str]) -> Option<RecordBatch> {
    let schema = shape.schema();
    let columns = names.iter().map(|name| schema.index_of(name)).collect::<Result<Vec<_>, _>>().ok()?;
    let result = Transformer::new(InputFormat::Protobuf)
        .options(TransformOptions::new().with_columns(columns))
        .metric_shape(shape, bytes)
        .ok()?;
    (!result.skipped.has_skipped()).then_some(result.batch)
}

impl Collection {
    pub(super) fn append(&self, db: &Connection, missed: u64) -> duckdb::Result<u64> {
        let points = &self.points;
        let count = points.sessions.len();
        let text = |s: &str| -> ArrayRef { Arc::new(StringArray::new_repeated(s, count)) };
        let number = |n| -> ArrayRef { Arc::new(UInt64Array::from_value(n, count)) };
        let millis = |ms| -> ArrayRef { Arc::new(Int64Array::from_value(ms, count)) };
        let fixed = self.weight();
        let weights = UInt64Array::from_iter_values(
            points.sessions.iter().flatten().map(|session| fixed + u64::try_from(session.len()).unwrap_or_default()),
        );
        let added = weights.values().iter().sum();
        // DuckDB's Arrow appender matches the table columns by position.
        let rows = RecordBatch::try_from_iter([
            ("worker", text(&self.worker)),
            ("instance", text(self.instance.as_str())),
            ("workspace", text(self.workspace.as_str())),
            ("project", text(self.project.as_str())),
            ("session_id", points.sessions.clone()),
            ("run_id", points.runs.clone()),
            ("cli", points.clis.clone()),
            ("pid", points.pids.clone()),
            ("batch", number(self.sequence)),
            ("observed_ns", points.observed_ns.clone()),
            ("received_ms", millis(self.received_ms)),
            ("age_ms", millis(self.age_ms)),
            ("resident_bytes", points.resident_bytes.clone()),
            ("missed", number(missed)),
            ("weight", Arc::new(weights)),
        ])
        .map_err(|e| Error::ToSqlConversionFailure(Box::new(e)))?;
        let mut appender = db.appender("agent_memory")?;
        appender.append_record_batch(rows)?;
        appender.flush()?;
        Ok(added)
    }
}
