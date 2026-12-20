use std::sync::Arc;

use duckdb::Connection;
use duckdb::arrow::array::{BinaryArray, BooleanArray, Int32Array, Int64Array, StringArray};
use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::trace::v1::Span;
use opentelemetry_proto::tonic::trace::v1::span::Event;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use prost::Message as _;

use super::columns::{Fields, Rows};

impl Rows<'_> {
    pub(super) fn logs(&self, db: &Connection) -> duckdb::Result<Option<u64>> {
        let Ok(mut request) = ExportLogsServiceRequest::decode(self.batch.otlp.as_slice()) else { return Ok(None) };
        let mut fields = Fields::default();
        let mut weights = Vec::new();
        let mut names = Vec::new();
        let mut times = Vec::new();
        let mut severity = Vec::new();
        let mut traces = Vec::new();
        let mut spans = Vec::new();
        for log in request.resource_logs.iter_mut().flat_map(|r| &mut r.scope_logs).flat_map(|s| &mut s.log_records) {
            let Some(bytes) = fields.push(&mut log.attributes) else { return Ok(None) };
            weights.push(self.weight(20 + log.event_name.len() + log.trace_id.len() + log.span_id.len() + bytes));
            names.push(log.event_name.as_str());
            times.push(log.time_unix_nano.cast_signed());
            severity.push(log.severity_number);
            traces.push(log.trace_id.as_slice());
            spans.push(log.span_id.as_slice());
        }
        self.append(
            db,
            "client_logs",
            weights,
            vec![
                ("event_name", Arc::new(StringArray::from(names))),
                ("observed_ns", Arc::new(Int64Array::from(times))),
                ("severity", Arc::new(Int32Array::from(severity))),
                ("trace_id", Arc::new(BinaryArray::from(traces))),
                ("span_id", Arc::new(BinaryArray::from(spans))),
                ("attributes", fields.array()?),
            ],
        )
    }

    pub(super) fn traces(&self, db: &Connection) -> duckdb::Result<Option<u64>> {
        let Ok(mut request) = ExportTraceServiceRequest::decode(self.batch.otlp.as_slice()) else { return Ok(None) };
        let mut events = Vec::new();
        let mut fields = Fields::default();
        let mut weights = Vec::new();
        let mut traces = Vec::new();
        let mut ids = Vec::new();
        let mut parents = Vec::new();
        let mut names = Vec::new();
        let mut starts = Vec::new();
        let mut ends = Vec::new();
        let mut statuses = Vec::new();
        let mut promoted = Vec::new();
        for span in request.resource_spans.iter_mut().flat_map(|r| &mut r.scope_spans).flat_map(|s| &mut s.spans) {
            let slow_or_failed = promote(span);
            let trace = span.trace_id.as_slice();
            let id = span.span_id.as_slice();
            for event in &mut span.events {
                events.push((trace, id, event));
            }
            let Some(bytes) = fields.push(&mut span.attributes) else { return Ok(None) };
            weights.push(self.weight(53 + span.parent_span_id.len() + span.name.len() + bytes));
            traces.push(trace);
            ids.push(id);
            parents.push(span.parent_span_id.as_slice());
            names.push(span.name.as_str());
            starts.push(span.start_time_unix_nano.cast_signed());
            ends.push(span.end_time_unix_nano.cast_signed());
            statuses.push(span.status.as_ref().map_or(0, |s| s.code));
            promoted.push(slow_or_failed);
        }
        let Some(added) = self.append(
            db,
            "client_spans",
            weights,
            vec![
                ("trace_id", Arc::new(BinaryArray::from(traces))),
                ("span_id", Arc::new(BinaryArray::from(ids))),
                ("parent_span_id", Arc::new(BinaryArray::from(parents))),
                ("name", Arc::new(StringArray::from(names))),
                ("start_ns", Arc::new(Int64Array::from(starts))),
                ("end_ns", Arc::new(Int64Array::from(ends))),
                ("status", Arc::new(Int32Array::from(statuses))),
                ("promoted", Arc::new(BooleanArray::from(promoted))),
                ("attributes", fields.array()?),
            ],
        )?
        else {
            return Ok(None);
        };
        self.events(db, events, added)
    }

    fn events(
        &self,
        db: &Connection,
        events: Vec<(&[u8], &[u8], &mut Event)>,
        added: u64,
    ) -> duckdb::Result<Option<u64>> {
        if events.is_empty() {
            return Ok(Some(added));
        }
        let mut fields = Fields::default();
        let mut weights = Vec::new();
        let mut names = Vec::new();
        let mut times = Vec::new();
        let mut traces = Vec::new();
        let mut ids = Vec::new();
        for (trace, id, event) in events {
            let Some(bytes) = fields.push(&mut event.attributes) else { return Ok(None) };
            weights.push(self.weight(40 + event.name.len() + bytes));
            names.push(event.name.as_str());
            times.push(event.time_unix_nano.cast_signed());
            traces.push(trace);
            ids.push(id);
        }
        Ok(self
            .append(
                db,
                "client_span_events",
                weights,
                vec![
                    ("trace_id", Arc::new(BinaryArray::from(traces))),
                    ("span_id", Arc::new(BinaryArray::from(ids))),
                    ("name", Arc::new(StringArray::from(names))),
                    ("observed_ns", Arc::new(Int64Array::from(times))),
                    ("attributes", fields.array()?),
                ],
            )?
            .map(|n| added + n))
    }
}

fn promote(span: &Span) -> bool {
    let duration = span.end_time_unix_nano.saturating_sub(span.start_time_unix_nano);
    span.status.as_ref().is_some_and(|s| s.code == i32::from(StatusCode::Error))
        || span.attributes.iter().any(|field| {
            let value = field.value.as_ref().and_then(|v| v.value.as_ref());
            match (field.key.as_str(), value) {
                ("dictation.retries", Some(Value::IntValue(1))) => true,
                ("dictation.outcome", Some(Value::StringValue(how))) => how == "failed",
                _ => false,
            }
        })
        || span.events.iter().any(|e| e.name == "dictation.model_load_retried")
        || match span.name.as_str() {
            "dictation.model.load" => duration >= 10_000_000_000,
            // Live recognition also waits for microphone input throughout a recording.
            "dictation.recording" | "microphone.capture" | "recognition.live" => false,
            _ => duration >= 2_000_000_000,
        }
}
