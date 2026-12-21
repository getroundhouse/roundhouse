use std::sync::Arc;
use std::time::SystemTime;

use opentelemetry::Context;
use opentelemetry::trace::TraceContextExt as _;
use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest as Request;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
use opentelemetry_proto::tonic::logs::v1::{LogRecord, ResourceLogs, ScopeLogs, SeverityNumber};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;

use super::Service;
use super::definitions::{self, Definitions};
use super::routes::{Destinations, Signal};
use super::wire::{resource, scope};

pub(crate) struct Logs(pub(super) Arc<Destinations>);

impl Logs {
    pub(crate) fn definitions(&self) -> &'static Definitions {
        self.0.definitions
    }
}

impl Definitions {
    pub(crate) fn keep_local(&self, meta: &Metadata<'_>) -> bool {
        meta.is_span()
            || meta.level() == &Level::ERROR
            || meta.name().starts_with("app.")
            || meta.name().starts_with("telemetry.")
            || meta.name() == "log.levels.unread"
            || self.event(meta.name()).is_some_and(|event| event.keep_local)
    }

    pub(crate) fn export_log(&self, meta: &Metadata<'_>) -> bool {
        meta.is_event() && self.event(meta.name()).is_some()
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let name = event.metadata().name();
        let Some(known) = self.0.definitions.event(name) else { return };
        let cx = Context::current();
        let targets = self.0.targets(&cx, known.device_wide);
        if targets.is_empty() {
            return;
        }
        let severity = match *event.metadata().level() {
            Level::TRACE => SeverityNumber::Trace,
            Level::DEBUG => SeverityNumber::Debug,
            Level::INFO => SeverityNumber::Info,
            Level::WARN => SeverityNumber::Warn,
            Level::ERROR => SeverityNumber::Error,
        };
        let elapsed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let mut fields = Fields { known, attributes: Vec::new() };
        event.record(&mut fields);
        let mut record = LogRecord {
            time_unix_nano: u64::try_from(elapsed.as_nanos()).unwrap_or_default(),
            severity_number: severity as i32,
            event_name: name.into(),
            attributes: fields.attributes,
            ..Default::default()
        };
        let active = cx.span();
        let span = active.span_context();
        if span.is_valid() {
            record.trace_id = span.trace_id().to_bytes().to_vec();
            record.span_id = span.span_id().to_bytes().to_vec();
        }
        self.0.send(&targets, Signal::Logs, &request(self.0.service, record));
    }
}

pub(super) fn request(service: Service, record: LogRecord) -> Request {
    let logs = ScopeLogs { scope: Some(scope(service.name())), log_records: vec![record], ..Default::default() };
    let group = ResourceLogs { resource: Some(resource(service)), scope_logs: vec![logs], ..Default::default() };
    Request { resource_logs: vec![group] }
}

struct Fields {
    known: &'static definitions::Event,
    attributes: Vec<KeyValue>,
}

impl Fields {
    fn add(&mut self, key: &Field, value: Value) {
        if definitions::admits(&self.known.attributes, key.name(), &value) {
            self.attributes.push(KeyValue {
                key: key.name().into(),
                value: Some(AnyValue { value: Some(value) }),
                ..Default::default()
            });
        }
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, key: &Field, value: &dyn std::fmt::Debug) {
        // Only format fields declared as UUIDs. Validation still checks the result.
        if self.known.attributes.iter().any(|a| a.name == key.name() && matches!(a.value, definitions::Value::Uuid)) {
            self.record_str(key, &format!("{value:?}"));
        }
    }

    fn record_str(&mut self, key: &Field, value: &str) {
        self.add(key, Value::StringValue(value.into()));
    }

    fn record_bool(&mut self, key: &Field, value: bool) {
        self.add(key, Value::BoolValue(value));
    }

    fn record_i64(&mut self, key: &Field, value: i64) {
        self.add(key, Value::IntValue(value));
    }

    fn record_u64(&mut self, key: &Field, value: u64) {
        if let Ok(n) = i64::try_from(value) {
            self.record_i64(key, n);
        }
    }
}
