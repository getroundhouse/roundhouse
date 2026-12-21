use std::sync::Arc;

use duckdb::Connection;
use duckdb::arrow::array::{BinaryArray, BooleanArray, Int32Array, Int64Array, StringArray};
use opentelemetry_proto::tonic::trace::v1::Span;
use telemetry_sdk::client::decode;

use super::columns::{Fields, Rows};

impl Rows<'_> {
    pub(super) fn logs(&self, db: &Connection) -> duckdb::Result<Option<u64>> {
        let Some(mut log) = decode::log(&self.batch.otlp) else { return Ok(None) };
        let mut fields = Fields::default();
        let Some(bytes) = fields.push(&mut log.attributes) else { return Ok(None) };
        let weight = self.weight(20 + log.event_name.len() + log.trace_id.len() + log.span_id.len() + bytes);
        self.append(
            db,
            "client_logs",
            vec![weight],
            vec![
                ("event_name", Arc::new(StringArray::from(vec![log.event_name]))),
                ("observed_ns", Arc::new(Int64Array::from(vec![log.time_unix_nano.cast_signed()]))),
                ("severity", Arc::new(Int32Array::from(vec![log.severity_number]))),
                ("trace_id", Arc::new(BinaryArray::from(vec![log.trace_id.as_slice()]))),
                ("span_id", Arc::new(BinaryArray::from(vec![log.span_id.as_slice()]))),
                ("attributes", fields.array()?),
            ],
        )
    }

    pub(super) fn traces(&self, db: &Connection) -> duckdb::Result<Option<u64>> {
        let Some(decode::DecodedSpan { mut span, promoted }) = decode::span(&self.batch.otlp) else { return Ok(None) };
        let mut fields = Fields::default();
        let Some(bytes) = fields.push(&mut span.attributes) else { return Ok(None) };
        let weight = self.weight(53 + span.parent_span_id.len() + span.name.len() + bytes);
        let status = span.status.as_ref().map_or(0, |s| s.code);
        let Some(added) = self.append(
            db,
            "client_spans",
            vec![weight],
            vec![
                ("trace_id", Arc::new(BinaryArray::from(vec![span.trace_id.as_slice()]))),
                ("span_id", Arc::new(BinaryArray::from(vec![span.span_id.as_slice()]))),
                ("parent_span_id", Arc::new(BinaryArray::from(vec![span.parent_span_id.as_slice()]))),
                ("name", Arc::new(StringArray::from(vec![span.name.as_str()]))),
                ("start_ns", Arc::new(Int64Array::from(vec![span.start_time_unix_nano.cast_signed()]))),
                ("end_ns", Arc::new(Int64Array::from(vec![span.end_time_unix_nano.cast_signed()]))),
                ("status", Arc::new(Int32Array::from(vec![status]))),
                ("promoted", Arc::new(BooleanArray::from(vec![promoted]))),
                ("attributes", fields.array()?),
            ],
        )?
        else {
            return Ok(None);
        };
        self.events(db, &mut span, added)
    }

    fn events(&self, db: &Connection, span: &mut Span, added: u64) -> duckdb::Result<Option<u64>> {
        let count = span.events.len();
        if count == 0 {
            return Ok(Some(added));
        }
        let mut fields = Fields::default();
        let mut weights = Vec::new();
        let mut names = Vec::new();
        let mut times = Vec::new();
        for event in &mut span.events {
            let Some(bytes) = fields.push(&mut event.attributes) else { return Ok(None) };
            weights.push(self.weight(40 + event.name.len() + bytes));
            names.push(event.name.as_str());
            times.push(event.time_unix_nano.cast_signed());
        }
        Ok(self
            .append(
                db,
                "client_span_events",
                weights,
                vec![
                    ("trace_id", Arc::new(BinaryArray::from(vec![span.trace_id.as_slice(); count]))),
                    ("span_id", Arc::new(BinaryArray::from(vec![span.span_id.as_slice(); count]))),
                    ("name", Arc::new(StringArray::from(names))),
                    ("observed_ns", Arc::new(Int64Array::from(times))),
                    ("attributes", fields.array()?),
                ],
            )?
            .map(|n| added + n))
    }
}
