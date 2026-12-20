use std::sync::Arc;
use std::time::Duration;

use opentelemetry::trace::Span as _;
use opentelemetry::{Array, Context, KeyValue, Value};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest as Request;
use opentelemetry_proto::tonic::common::v1::any_value::Value as Field;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span, Status, span};
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanProcessor};

use super::routes::{Destinations, ROUTE, Signal};
use super::wire::{decode, fields, resource, scope, timestamp};

pub(super) fn provider(destinations: Arc<Destinations>) -> SdkTracerProvider {
    SdkTracerProvider::builder().with_span_processor(Spans(destinations)).build()
}

struct Spans(Arc<Destinations>);

impl std::fmt::Debug for Spans {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Spans")
    }
}

impl SpanProcessor for Spans {
    fn on_start(&self, span: &mut opentelemetry_sdk::trace::Span, cx: &Context) {
        let Some(data) = span.exported_data() else { return };
        if data.instrumentation_scope.name() != "dictation" {
            return;
        }
        let targets = self.0.targets(cx, data.name == "dictation.model.load");
        span.set_attribute(KeyValue::new(ROUTE, Value::Array(Array::I64(targets))));
    }

    fn on_end(&self, mut data: SpanData) {
        if data.instrumentation_scope.name() != "dictation" || !data.span_context.is_sampled() {
            return;
        }
        let Some(index) = data.attributes.iter().position(|a| a.key.as_str() == ROUTE) else { return };
        let Value::Array(Array::I64(targets)) = data.attributes.swap_remove(index).value else { return };
        if targets.is_empty() {
            return;
        }
        let Some(span) = clean(data.into()) else { return };
        self.0.send(&targets, Signal::Traces, &request(span));
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
        Ok(())
    }
}

pub(super) fn request(span: Span) -> Request {
    let spans = ScopeSpans { scope: Some(scope("dictation")), spans: vec![span], ..Default::default() };
    let group = ResourceSpans { resource: Some(resource()), scope_spans: vec![spans], ..Default::default() };
    Request { resource_spans: vec![group] }
}

pub fn approved_traces(bytes: &[u8]) -> bool {
    let Some(batch) = decode::<Request>(bytes) else { return false };
    let span = batch.resource_spans.first().and_then(|r| r.scope_spans.first()).and_then(|s| s.spans.first());
    span.cloned().and_then(clean).is_some_and(|span| batch == request(span))
}

// Rebuild the wire representation from the safe parts of a span. In particular
// the SDK's status message, trace state, links and arbitrary events are private.
fn clean(mut span: Span) -> Option<Span> {
    if !matches!(
        span.name.as_str(),
        "dictation.recording"
            | "dictation.finish"
            | "dictation.model.load"
            | "microphone.open"
            | "microphone.capture"
            | "recognition.live"
            | "recognition.finalize"
    ) || span.trace_id.len() != 16
        || span.span_id.len() != 8
        || !matches!(span.parent_span_id.len(), 0 | 8)
        || !timestamp(span.start_time_unix_nano)
        || !timestamp(span.end_time_unix_nano)
        || span.end_time_unix_nano < span.start_time_unix_nano
    {
        return None;
    }
    span.attributes.retain(|field| fields(std::slice::from_ref(field), |key, value| approved(&span.name, key, value)));
    if !fields(&span.attributes, |_, _| true) {
        return None;
    }
    span.events.retain(|e| span.name == "dictation.model.load" && event(e));
    let code = span.status.as_ref().map_or(0, |s| s.code);
    if !(0..=2).contains(&code) {
        return None;
    }
    Some(Span {
        trace_id: span.trace_id,
        span_id: span.span_id,
        parent_span_id: span.parent_span_id,
        name: span.name,
        kind: span::SpanKind::Internal as i32,
        start_time_unix_nano: span.start_time_unix_nano,
        end_time_unix_nano: span.end_time_unix_nano,
        status: Some(Status { code, message: String::new() }),
        attributes: span.attributes,
        events: span.events,
        ..Default::default()
    })
}

fn event(e: &span::Event) -> bool {
    timestamp(e.time_unix_nano)
        && match e.name.as_str() {
            "app.visibility_changed" => {
                fields(&e.attributes, |key, value| key == "in_front" && matches!(value, Field::BoolValue(_)))
            }
            "dictation.model_load_retried" => e.attributes.is_empty(),
            _ => false,
        }
}

fn approved(span: &str, key: &str, value: &Field) -> bool {
    match (span, key, value) {
        ("dictation.recording", "dictation.outcome", Field::StringValue(how)) => super::wire::outcome(how),
        ("dictation.recording", "dictation.language", Field::StringValue(lang)) => matches!(
            lang.as_str(),
            "auto"
                | "bg"
                | "hr"
                | "cs"
                | "da"
                | "nl"
                | "en"
                | "et"
                | "fi"
                | "fr"
                | "de"
                | "el"
                | "hu"
                | "it"
                | "lv"
                | "lt"
                | "mt"
                | "pl"
                | "pt"
                | "ro"
                | "ru"
                | "sk"
                | "sl"
                | "es"
                | "sv"
                | "uk"
        ),
        ("dictation.model.load", "dictation.retries", Field::IntValue(0 | 1))
        | ("dictation.model.load", "dictation.started_in_front", Field::BoolValue(_))
        | ("recognition.finalize", "dictation.empty", Field::BoolValue(_)) => true,
        _ => false,
    }
}
