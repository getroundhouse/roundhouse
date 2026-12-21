use std::sync::Arc;
use std::time::Duration;

use opentelemetry::trace::Span as _;
use opentelemetry::{Array, Context, KeyValue, Value};
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest as Request;
use opentelemetry_proto::tonic::trace::v1::status::StatusCode;
use opentelemetry_proto::tonic::trace::v1::{ResourceSpans, ScopeSpans, Span, Status, span};
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanProcessor};

use super::Service;
use super::definitions::{self, Definitions};
use super::routes::{Destinations, ROUTE, Signal};
use super::wire::{PROMOTED, fields, resource, scope, timestamp};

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
        let Some(known) = self.0.definitions.span(&data.name) else { return };
        if data.instrumentation_scope.name() != known.scope {
            return;
        }
        let targets = self.0.targets(cx, known.device_wide);
        span.set_attribute(KeyValue::new(ROUTE, Value::Array(Array::I64(targets))));
    }

    fn on_end(&self, mut data: SpanData) {
        let Some(known) = self.0.definitions.span(&data.name) else { return };
        if data.instrumentation_scope.name() != known.scope || !data.span_context.is_sampled() {
            return;
        }
        let Some(index) = data.attributes.iter().position(|a| a.key.as_str() == ROUTE) else { return };
        let Value::Array(Array::I64(targets)) = data.attributes.swap_remove(index).value else { return };
        if targets.is_empty() {
            return;
        }
        let Some(span) = clean(self.0.definitions, data.into(), known) else { return };
        let promoted = promote(self.0.definitions, known, &span);
        self.0.send(&targets, Signal::Traces, &request(self.0.service, &known.scope, span, promoted));
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
        Ok(())
    }
}

fn promote(definitions: &Definitions, known: &definitions::Span, span: &Span) -> bool {
    let elapsed = Duration::from_nanos(span.end_time_unix_nano - span.start_time_unix_nano);
    span.status.as_ref().is_some_and(|status| status.code == i32::from(StatusCode::Error))
        || known.slow_ms.is_some_and(|ms| elapsed >= Duration::from_millis(ms.get()))
        || span.events.iter().any(|e| definitions.event(&e.name).is_some_and(|event| event.promote_trace))
}

pub(super) fn request(service: Service, instrument: &str, mut span: Span, promoted: bool) -> Request {
    if promoted {
        span.attributes.push((&KeyValue::new(PROMOTED, true)).into());
    }
    let spans = ScopeSpans { scope: Some(scope(instrument)), spans: vec![span], ..Default::default() };
    let group = ResourceSpans { resource: Some(resource(service)), scope_spans: vec![spans], ..Default::default() };
    Request { resource_spans: vec![group] }
}

// Rebuild the wire representation from the safe parts of a span. In particular
// the SDK's status message, trace state, links and arbitrary events are private.
fn clean(definitions: &Definitions, mut span: Span, known: &definitions::Span) -> Option<Span> {
    span.attributes.retain(|field| {
        field.key != PROMOTED
            && fields(std::slice::from_ref(field), |key, value| definitions::admits(&known.attributes, key, value))
    });
    span.events.retain(|e| known.events.contains(&e.name) && event(definitions, e));
    let code = span.status.as_ref().map_or(0, |s| s.code);
    let clean = Span {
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
    };
    super::decode::valid_span(&clean).then_some(clean)
}

fn event(definitions: &Definitions, e: &span::Event) -> bool {
    timestamp(e.time_unix_nano)
        && definitions
            .event(&e.name)
            .is_some_and(|known| fields(&e.attributes, |key, value| definitions::admits(&known.attributes, key, value)))
}
