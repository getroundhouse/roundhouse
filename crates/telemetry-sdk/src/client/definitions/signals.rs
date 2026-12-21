use std::num::NonZeroU64;

use serde::Deserialize;

use super::Attribute;

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Definitions {
    pub events: Vec<Event>,
    pub spans: Vec<Span>,
    pub metrics: Vec<Metric>,
}

impl Definitions {
    pub fn event(&self, name: &str) -> Option<&Event> {
        self.events.iter().find(|event| event.name == name)
    }

    pub fn span(&self, name: &str) -> Option<&Span> {
        self.spans.iter().find(|span| span.name == name)
    }

    pub fn metric(&self, name: &str) -> Option<&Metric> {
        self.metrics.iter().find(|metric| metric.name == name)
    }
}

/// A log event. A span can carry one with the same name.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub name: String,
    pub description: String,
    /// Sent to all paired hubs if the event has no specific owner.
    pub device_wide: bool,
    #[serde(default)]
    pub(crate) keep_local: bool,
    /// When carried by a span, this event calls for keeping the whole trace longer.
    #[serde(default)]
    pub(crate) promote_trace: bool,
    #[serde(default)]
    pub attributes: Vec<Attribute>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub name: String,
    pub scope: String,
    pub description: String,
    pub device_wide: bool,
    #[serde(default)]
    pub attributes: Vec<Attribute>,
    /// Omit for operations that wait for user input or have no slow threshold.
    pub(crate) slow_ms: Option<NonZeroU64>,
    /// Names of events this span can carry.
    #[serde(default)]
    pub events: Vec<String>,
}

/// A measurement without attributes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metric {
    pub name: String,
    pub description: String,
    pub unit: String,
    pub kind: MetricKind,
    pub scope: String,
    pub device_wide: bool,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MetricKind {
    Gauge,
    Histogram,
}
