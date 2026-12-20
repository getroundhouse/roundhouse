use std::io::Write as _;

use opentelemetry::trace::TraceContextExt as _;
use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime as _, SystemTime};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;

/// What tracing names an event that isn't named: where it is in the source.
const UNNAMED: &str = "event ";

/// What's put before the fields of an event from the `log` crate, which say where in the source it's from.
const FROM_LOG: &str = "log.";

/// Writes each line all at once, so lines from several processes appending to one file don't mix.
pub(crate) struct JsonLines<W> {
    service: &'static str,
    to: W,
}

impl<W> JsonLines<W> {
    pub(crate) fn to(service: &'static str, to: W) -> Self {
        Self { service, to }
    }
}

impl<S, W> Layer<S> for JsonLines<W>
where
    S: Subscriber + for<'s> LookupSpan<'s>,
    W: for<'w> MakeWriter<'w> + 'static,
{
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let Some(span) = context.span(id) else { return };
        let mut fields = Fields::default();
        attributes.record(&mut fields);
        span.extensions_mut().insert(fields);
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, S>) {
        let Some(span) = context.span(id) else { return };
        if let Some(fields) = span.extensions_mut().get_mut::<Fields>() {
            values.record(fields);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, S>) {
        let mut line = line(self.service, event, &context).to_string();
        line.push('\n');
        // Nothing can be done about a log that can't be written, least of all logging it.
        let _ = self.to.make_writer_for(event.metadata()).write_all(line.as_bytes());
    }
}

/// An inner span's fields stand in place of an outer's.
fn line<S>(service: &'static str, event: &Event<'_>, context: &Context<'_, S>) -> Value
where
    S: Subscriber + for<'s> LookupSpan<'s>,
{
    let metadata = event.metadata();
    let mut fields = Fields::default();
    event.record(&mut fields);
    let from_log = fields.take_from_log();
    let mut around = Map::new();
    for span in context.event_scope(event).into_iter().flat_map(tracing_subscriber::registry::Scope::from_root) {
        if let Some(span_fields) = span.extensions().get::<Fields>() {
            around.extend(span_fields.0.clone());
        }
    }
    let mut line = Map::new();
    line.insert("time".into(), now().into());
    line.insert("service.name".into(), service.into());
    line.insert("level".into(), metadata.level().as_str().into());
    line.insert("target".into(), from_log.unwrap_or_else(|| metadata.target().into()));
    let active = opentelemetry::Context::current();
    let span = active.span();
    let ids = span.span_context();
    if ids.is_valid() {
        line.insert("trace_id".into(), ids.trace_id().to_string().into());
        line.insert("span_id".into(), ids.span_id().to_string().into());
    }
    if !metadata.name().starts_with(UNNAMED) && !metadata.name().starts_with("log event") {
        line.insert("event".into(), metadata.name().into());
    }
    if let Some(message) = fields.0.remove("message") {
        line.insert("message".into(), message);
    }
    if !fields.0.is_empty() {
        line.insert("fields".into(), fields.0.into());
    }
    if !around.is_empty() {
        line.insert("context".into(), around.into());
    }
    line.into()
}

fn now() -> String {
    let mut now = String::new();
    // Writing to a string doesn't fail.
    let _ = SystemTime.format_time(&mut Writer::new(&mut now));
    now
}

#[derive(Default)]
struct Fields(Map<String, Value>);

impl Fields {
    fn take_from_log(&mut self) -> Option<Value> {
        let target = self.0.remove("log.target");
        self.0.retain(|name, _| !name.starts_with(FROM_LOG));
        target
    }

    fn set(&mut self, field: &Field, value: impl Into<Value>) {
        self.0.insert(field.name().into(), value.into());
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.set(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.set(field, value);
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.set(field, value);
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.set(field, value);
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.set(field, value);
    }

    /// Records `value` as a number where it fits one, as a time in milliseconds does, rather than as text.
    fn record_u128(&mut self, field: &Field, value: u128) {
        match u64::try_from(value) {
            Ok(value) => self.set(field, value),
            Err(_) => self.set(field, value.to_string()),
        }
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.set(field, value);
    }
}
