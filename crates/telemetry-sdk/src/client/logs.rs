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

use super::routes::{Destinations, Signal};
use super::wire::{decode, resource, scope};

pub(crate) struct Logs(pub(super) Arc<Destinations>);

pub(crate) fn keep_local(meta: &Metadata<'_>) -> bool {
    meta.is_span()
        || meta.level() == &Level::ERROR
        || meta.name().starts_with("app.")
        || meta.name().starts_with("telemetry.")
        || matches!(meta.name(), "log.levels.unread" | "dictation.microphone_denied")
}

pub(crate) fn export_log(meta: &Metadata<'_>) -> bool {
    meta.is_event() && device_wide(meta.name()).is_some()
}

fn device_wide(name: &str) -> Option<bool> {
    match name {
        "app.started"
        | "app.visibility_changed"
        | "app.preferences_failed"
        | "app.settings_failed"
        | "app.window_failed"
        | "process.panicked"
        | "dictation.model_load_retried"
        | "dictation.unready"
        | "dictation.doesnt_run_here"
        | "dictation.inputs_unavailable"
        | "dictation.priority_failed" => Some(true),
        "app.connected"
        | "app.disconnected"
        | "dictation.started"
        | "dictation.microphone_opened"
        | "dictation.microphone_denied"
        | "dictation.stopped"
        | "dictation.backgrounded"
        | "dictation.failed"
        | "dictation.ended"
        | "dictation.progress"
        | "dictation.stalled"
        | "dictation.observer_failed"
        | "dictation.live_window_chosen"
        | "microphone.interrupted"
        | "microphone.service_lost"
        | "microphone.route_changed"
        | "microphone.session_failed"
        | "microphone.render_failed"
        | "microphone.unit_failed" => Some(false),
        _ => None,
    }
}

impl<S: Subscriber> Layer<S> for Logs {
    fn on_event(&self, event: &Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let name = event.metadata().name();
        let Some(device) = device_wide(name) else { return };
        let cx = Context::current();
        let targets = self.0.targets(&cx, device);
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
        let mut fields = Fields { name, attributes: Vec::new() };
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
        self.0.send(&targets, Signal::Logs, &request(record));
    }
}

pub(super) fn request(record: LogRecord) -> Request {
    let logs = ScopeLogs { scope: Some(scope("roundhouse-ios")), log_records: vec![record], ..Default::default() };
    let group = ResourceLogs { resource: Some(resource()), scope_logs: vec![logs], ..Default::default() };
    Request { resource_logs: vec![group] }
}

pub fn approved_logs(bytes: &[u8]) -> bool {
    let Some(batch) = decode::<Request>(bytes) else { return false };
    let Some(log) = batch.resource_logs.first().and_then(|r| r.scope_logs.first()).and_then(|s| s.log_records.first())
    else {
        return false;
    };
    let ids = (log.trace_id.len(), log.span_id.len());
    device_wide(&log.event_name).is_some()
        && matches!(ids, (0, 0) | (16, 8))
        && matches!(log.severity_number, 1 | 5 | 9 | 13 | 17)
        && super::wire::timestamp(log.time_unix_nano)
        && super::wire::fields(&log.attributes, |key, value| approved(&log.event_name, key, value))
        && batch
            == request(LogRecord {
                event_name: log.event_name.clone(),
                severity_number: log.severity_number,
                time_unix_nano: log.time_unix_nano,
                trace_id: log.trace_id.clone(),
                span_id: log.span_id.clone(),
                attributes: log.attributes.clone(),
                ..Default::default()
            })
}

fn approved(name: &str, key: &str, value: &Value) -> bool {
    match (name, key, value) {
        ("dictation.progress", "last" | "microphone_opened" | "input_closed", Value::BoolValue(_))
        | ("dictation.stalled", "capture" | "recognition" | "finalizer" | "field", Value::BoolValue(_))
        | ("app.visibility_changed", "in_front", Value::BoolValue(_))
        | (
            "dictation.progress",
            "elapsed_ms" | "first_audio_ms" | "audio_ms" | "audio_age_ms" | "gap_ms" | "peak_percent" | "processed_ms"
            | "processed_age_ms" | "decoded_through_ms" | "backlog_ms" | "slowest_live_ms" | "updates" | "previews"
            | "update_age_ms" | "finalizations" | "finalized" | "final_age_ms" | "empty_results" | "final_ms"
            | "received" | "received_age_ms" | "applied" | "applied_age_ms" | "inserted",
            Value::IntValue(_),
        )
        | ("dictation.started", "hinted", Value::IntValue(_))
        | ("dictation.microphone_opened", "sample_rate" | "channels", Value::IntValue(_))
        | ("dictation.ended", "recorded_ms" | "final_text_ms", Value::IntValue(_))
        | ("dictation.live_window_chosen", "step_ms", Value::IntValue(_))
        | ("microphone.route_changed", "reason", Value::IntValue(_))
        | ("microphone.render_failed", "count", Value::IntValue(_))
        | (
            "microphone.session_failed" | "microphone.render_failed" | "microphone.unit_failed",
            "code",
            Value::IntValue(_),
        ) => true,
        ("dictation.started" | "dictation.microphone_denied", "place", Value::StringValue(place)) => matches!(
            place.as_str(),
            "composer"
                | "new_workspace"
                | "queued_prompt"
                | "diff_comment"
                | "answer"
                | "proposal_note"
                | "proposal_answer"
        ),
        ("dictation.started", "recording_id", Value::StringValue(id)) => {
            uuid::Uuid::try_parse(id).is_ok_and(|parsed| parsed.get_version_num() == 4 && parsed.to_string() == *id)
        }
        ("dictation.unready", "step", Value::StringValue(step)) => {
            matches!(step.as_str(), "download" | "start" | "prepare")
        }
        ("dictation.ended", "how", Value::StringValue(how)) => super::wire::outcome(how),
        ("dictation.failed", "error", Value::StringValue(kind)) => matches!(
            kind.as_str(),
            "engine"
                | "audio_backlog"
                | "denied"
                | "not_asked"
                | "missing"
                | "disconnected"
                | "interrupted"
                | "microphone"
        ),
        _ => false,
    }
}

struct Fields {
    name: &'static str,
    attributes: Vec<KeyValue>,
}

impl Fields {
    fn add(&mut self, key: &Field, value: Value) {
        if approved(self.name, key.name(), &value) {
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
        if self.name == "dictation.started" && key.name() == "recording_id" {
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
