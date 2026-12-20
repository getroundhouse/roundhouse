use std::sync::Arc;

use duckdb::arrow::array::{
    Array, ArrayRef, BooleanArray, Float64Array, Int64Array, ListArray, StringArray, StructArray, UInt64Array,
};
use duckdb::arrow::buffer::OffsetBuffer;
use duckdb::arrow::datatypes::Field;
use duckdb::arrow::record_batch::RecordBatch;
use duckdb::{Connection, Error};
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use protocol::client::telemetry::Batch;

pub(super) struct Rows<'a> {
    pub(super) device: &'a str,
    pub(super) batch: &'a Batch,
    pub(super) now: i64,
}

impl Rows<'_> {
    /// The shared columns have four fixed-width values, including weight itself.
    pub(super) fn weight(&self, extra: usize) -> u64 {
        u64::try_from(32 + self.device.len() + self.batch.producer.len() + extra).unwrap_or_default()
    }

    pub(super) fn append(
        &self,
        db: &Connection,
        table: &str,
        weights: Vec<u64>,
        columns: Vec<(&str, ArrayRef)>,
    ) -> duckdb::Result<Option<u64>> {
        let count = weights.len();
        if count == 0 {
            return Ok(None);
        }
        let added = weights.iter().sum();
        let text = |s: &str| -> ArrayRef { Arc::new(StringArray::new_repeated(s, count)) };
        let number = |n: u64| -> ArrayRef { Arc::new(UInt64Array::from_value(n, count)) };
        let shared = [
            ("device", text(self.device)),
            ("producer", text(&self.batch.producer)),
            ("batch", number(self.batch.sequence)),
            ("received_ms", Arc::new(Int64Array::from_value(self.now, count))),
            ("age_ms", number(self.batch.age_ms)),
            ("weight", Arc::new(UInt64Array::from(weights))),
        ];
        let rows = RecordBatch::try_from_iter(shared.into_iter().chain(columns))
            .map_err(|e| Error::ToSqlConversionFailure(Box::new(e)))?;
        let mut appender = db.appender(table)?;
        appender.append_record_batch(rows)?;
        appender.flush()?;
        Ok(Some(added))
    }
}

/// Only the approved scalar attributes reach these columns. Sort keys so
/// equivalent dimensions compare equal when summarizing metric points.
#[derive(Default)]
pub(super) struct Fields<'a> {
    lengths: Vec<usize>,
    keys: Vec<&'a str>,
    integers: Vec<Option<i64>>,
    numbers: Vec<Option<f64>>,
    flags: Vec<Option<bool>>,
    labels: Vec<Option<&'a str>>,
}

impl<'a> Fields<'a> {
    pub(super) fn push(&mut self, fields: &'a mut [KeyValue]) -> Option<usize> {
        self.lengths.push(fields.len());
        fields.sort_unstable_by(|a, b| a.key.cmp(&b.key));
        let mut bytes = 0;
        for field in fields {
            self.keys.push(&field.key);
            let (mut integer, mut number, mut flag, mut label) = (None, None, None, None);
            match field.value.as_ref()?.value.as_ref()? {
                Value::IntValue(n) => integer = Some(*n),
                Value::DoubleValue(n) => number = Some(*n),
                Value::BoolValue(b) => flag = Some(*b),
                Value::StringValue(s) => label = Some(s.as_str()),
                Value::ArrayValue(_) | Value::KvlistValue(_) | Value::BytesValue(_) | Value::StringValueStrindex(_) => {
                    return None;
                }
            }
            bytes += field.key.len() + 17 + label.map_or(0, str::len);
            self.integers.push(integer);
            self.numbers.push(number);
            self.flags.push(flag);
            self.labels.push(label);
        }
        Some(bytes)
    }

    pub(super) fn array(self) -> duckdb::Result<ArrayRef> {
        let columns: Vec<(&str, ArrayRef)> = vec![
            ("name", Arc::new(StringArray::from(self.keys))),
            ("int_value", Arc::new(Int64Array::from(self.integers))),
            ("double_value", Arc::new(Float64Array::from(self.numbers))),
            ("bool_value", Arc::new(BooleanArray::from(self.flags))),
            ("label", Arc::new(StringArray::from(self.labels))),
        ];
        let values = StructArray::try_from(columns).map_err(|e| Error::ToSqlConversionFailure(Box::new(e)))?;
        let item = Arc::new(Field::new("item", values.data_type().clone(), false));
        Ok(Arc::new(ListArray::new(item, OffsetBuffer::from_lengths(self.lengths), Arc::new(values), None)))
    }
}
