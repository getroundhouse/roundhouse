//! Project OTLP directly to numeric columns. The admitted link supplies the source.

use std::sync::Arc;

use duckdb::arrow::array::{ArrayRef, Int64Array, StringArray, UInt32Array, UInt64Array};
use duckdb::arrow::compute::cast;
use duckdb::arrow::datatypes::DataType;
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::{Connection, Error};
use otlp2records::{InputFormat, MetricShape, TransformOptions, Transformer};

use super::database::Collection;

pub(crate) struct Readings {
    runs: ArrayRef,
    clis: ArrayRef,
    pids: ArrayRef,
    observed_ns: ArrayRef,
    resident_bytes: ArrayRef,
}

impl Readings {
    pub(crate) fn from_otlp(bytes: &[u8]) -> Option<Self> {
        // Check identities before conversion. otlp2records takes bytes, so
        // this costs a second protobuf pass over at most 64 KiB.
        let processes = telemetry::memory_processes(bytes)?;
        let sums = project(bytes, MetricShape::Sum, &["time_unix_nano", "int_value"])?;
        if sums.num_rows() != processes.len() {
            return None;
        }
        let selected = |name: &str, kind| {
            let column = cast(sums.column_by_name(name)?, &kind).ok()?;
            // A missing integer, a double or a negative byte count must
            // never become a zero. Safe Arrow casts put nulls in their place.
            (column.null_count() == 0).then_some(column)
        };
        Some(Self {
            runs: Arc::new(UInt64Array::from_iter_values(processes.iter().map(|p| p.run))),
            clis: Arc::new(UInt32Array::from_iter_values(processes.iter().map(|p| p.cli))),
            pids: Arc::new(UInt32Array::from_iter_values(processes.iter().map(|p| p.pid))),
            // DuckDB timestamps can round to microseconds. Keep integer nanoseconds.
            observed_ns: selected("time_unix_nano", DataType::Int64)?,
            resident_bytes: selected("int_value", DataType::UInt64)?,
        })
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
        let count = points.runs.len();
        let text = |s: &str| -> ArrayRef { Arc::new(StringArray::new_repeated(s, count)) };
        let number = |n| -> ArrayRef { Arc::new(UInt64Array::from_value(n, count)) };
        let millis = |ms| -> ArrayRef { Arc::new(Int64Array::from_value(ms, count)) };
        let weight = self.weight();
        // DuckDB's Arrow appender matches the table columns by position.
        let rows = RecordBatch::try_from_iter([
            ("worker", text(&self.worker)),
            ("instance", text(self.instance.as_str())),
            ("workspace", text(self.workspace.as_str())),
            ("project", text(self.project.as_str())),
            ("run_id", points.runs.clone()),
            ("cli", points.clis.clone()),
            ("pid", points.pids.clone()),
            ("batch", number(self.sequence)),
            ("observed_ns", points.observed_ns.clone()),
            ("received_ms", millis(self.received_ms)),
            ("age_ms", millis(self.age_ms)),
            ("resident_bytes", points.resident_bytes.clone()),
            ("missed", number(missed)),
            ("weight", number(weight)),
        ])
        .map_err(|e| Error::ToSqlConversionFailure(Box::new(e)))?;
        let mut appender = db.appender("agent_memory")?;
        appender.append_record_batch(rows)?;
        appender.flush()?;
        Ok(weight * u64::try_from(count).unwrap_or_default())
    }
}
