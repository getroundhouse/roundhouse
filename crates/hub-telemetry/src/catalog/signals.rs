//! Project the client declarations known to this build onto their storage tables.

use client_signals::SIGNALS;
use telemetry_sdk::client::definitions::{Attribute as Defined, Event, MetricKind, Value};

use super::model::{Attribute, Signal};

/// Log events, found in `client_logs` by `event_name`.
pub(super) fn events() -> Vec<Signal> {
    SIGNALS
        .events
        .iter()
        .map(|event| from_event("event", "event_name", event, with_scope(&event.description, event.device_wide)))
        .collect()
}

/// Spans, found in `client_spans` by `name`.
pub(super) fn spans() -> Vec<Signal> {
    SIGNALS
        .spans
        .iter()
        .map(|span| Signal {
            kind: "span",
            name: &span.name,
            description: with_scope(&span.description, span.device_wide),
            predicate: matching("name", &span.name),
            unit: None,
            metric_kind: None,
            attributes: span.attributes.iter().map(attribute).collect(),
        })
        .collect()
}

/// The events a span carries, found in `client_span_events` by `name`.
pub(super) fn span_events() -> Vec<Signal> {
    let carried = SIGNALS.spans.iter().flat_map(|span| span.events.iter().map(move |name| (&span.name, name)));
    carried
        .filter_map(|(span, name)| {
            let event = SIGNALS.event(name)?;
            Some(from_event("span_event", "name", event, format!("{} A `{span}` span carries it.", event.description)))
        })
        .collect()
}

/// Metrics, found by `name`. `reading` says where each kind's value is stored in the table.
pub(super) fn metrics(reading: fn(MetricKind) -> &'static str) -> Vec<Signal> {
    SIGNALS
        .metrics
        .iter()
        .map(|metric| Signal {
            kind: "metric",
            name: &metric.name,
            description: format!("{} {}", with_scope(&metric.description, metric.device_wide), reading(metric.kind)),
            predicate: matching("name", &metric.name),
            unit: Some(&metric.unit),
            metric_kind: Some(match metric.kind {
                MetricKind::Gauge => "gauge",
                MetricKind::Histogram => "histogram",
            }),
            attributes: Vec::new(),
        })
        .collect()
}

fn from_event(kind: &'static str, column: &str, event: &'static Event, description: String) -> Signal {
    Signal {
        kind,
        name: &event.name,
        description,
        predicate: matching(column, &event.name),
        unit: None,
        metric_kind: None,
        attributes: event.attributes.iter().map(attribute).collect(),
    }
}

fn matching(column: &str, name: &str) -> String {
    format!("{column} = '{name}'")
}

fn with_scope(description: &str, device_wide: bool) -> String {
    if device_wide {
        format!("{description} Without a specific owner, it goes to all paired hubs.")
    } else {
        description.into()
    }
}

fn attribute(defined: &'static Defined) -> Attribute {
    let (sql_type, helper, choices) = match &defined.value {
        Value::Bool => ("BOOLEAN", "get_bool", String::new()),
        Value::Int => ("BIGINT", "get_int", String::new()),
        Value::IntOneOf(numbers) => ("BIGINT", "get_int", one_of(numbers.iter().map(i64::to_string))),
        Value::OneOf(texts) => ("VARCHAR", "get_text", one_of(texts.iter().cloned())),
        Value::Uuid => ("VARCHAR", "get_text", " A lowercase UUID.".into()),
    };
    Attribute {
        name: &defined.name,
        sql_type,
        description: format!("{}{choices}", defined.description),
        unit: defined.unit.as_deref(),
        sql: format!("attributes.{helper}('{}')", defined.name),
    }
}

fn one_of(values: impl Iterator<Item = String>) -> String {
    let values: Vec<_> = values.map(|value| format!("`{value}`")).collect();
    format!(" One of {}.", values.join(", "))
}
