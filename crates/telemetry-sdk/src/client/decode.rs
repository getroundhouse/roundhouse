//! The OTLP shapes supported by client telemetry. Only the producer filters signal names and
//! attribute values. A newer producer can send observations absent from this build's catalog.

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::common::v1::{InstrumentationScope, KeyValue};
use opentelemetry_proto::tonic::logs::v1::LogRecord;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, HistogramDataPoint, Metric, NumberDataPoint, number_data_point,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_proto::tonic::trace::v1::{Span, span};

use super::wire::{PROMOTED, decode, fields, timestamp};

pub fn log(bytes: &[u8]) -> Option<LogRecord> {
    let group = single(decode::<ExportLogsServiceRequest>(bytes)?.resource_logs)?;
    let scope = single(group.scope_logs)?;
    let log = single(scope.log_records)?;
    let valid = resource(group.resource.as_ref()?)
        && group.schema_url.is_empty()
        && instrument(scope.scope.as_ref()?)
        && scope.schema_url.is_empty()
        && !log.event_name.is_empty()
        && timestamp(log.time_unix_nano)
        && matches!((log.trace_id.len(), log.span_id.len()), (0, 0) | (16, 8))
        && matches!(log.severity_number, 1 | 5 | 9 | 13 | 17)
        && log.body.is_none()
        && log.severity_text.is_empty()
        && log.flags == 0
        && log.observed_time_unix_nano == 0
        && log.dropped_attributes_count == 0
        && attributes(&log.attributes);
    valid.then_some(log)
}

pub struct DecodedSpan {
    pub span: Span,
    /// The producer requested extended retention for the trace.
    pub promoted: bool,
}

pub fn span(bytes: &[u8]) -> Option<DecodedSpan> {
    let group = single(decode::<ExportTraceServiceRequest>(bytes)?.resource_spans)?;
    let scope = single(group.scope_spans)?;
    let mut span = single(scope.spans)?;
    let valid = resource(group.resource.as_ref()?)
        && group.schema_url.is_empty()
        && instrument(scope.scope.as_ref()?)
        && scope.schema_url.is_empty()
        && valid_span(&span);
    if !valid {
        return None;
    }
    let promoted = if let Some(i) = span.attributes.iter().position(|a| a.key == PROMOTED) {
        let Value::BoolValue(value) = span.attributes.remove(i).value?.value? else { return None };
        value
    } else {
        false
    };
    Some(DecodedSpan { span, promoted })
}

pub fn metrics(bytes: &[u8]) -> Option<Vec<Metric>> {
    let group = single(decode::<ExportMetricsServiceRequest>(bytes)?.resource_metrics)?;
    if !resource(group.resource.as_ref()?) || !group.schema_url.is_empty() {
        return None;
    }
    let mut metrics = Vec::new();
    for scope in group.scope_metrics {
        if !instrument(scope.scope.as_ref()?)
            || !scope.schema_url.is_empty()
            || scope.metrics.is_empty()
            || !scope.metrics.iter().all(valid_metric)
        {
            return None;
        }
        metrics.extend(scope.metrics);
    }
    (!metrics.is_empty()).then_some(metrics)
}

fn single<T>(mut items: Vec<T>) -> Option<T> {
    if items.len() == 1 { items.pop() } else { None }
}

// Service and scope names describe the sender. Only the authenticated connection identifies the device.
fn resource(resource: &Resource) -> bool {
    let [service] = resource.attributes.as_slice() else { return false };
    resource.dropped_attributes_count == 0
        && resource.entity_refs.is_empty()
        && service.key == "service.name"
        && service.key_strindex == 0
        && matches!(service.value.as_ref().and_then(|a| a.value.as_ref()), Some(Value::StringValue(name)) if !name.is_empty())
}

fn instrument(scope: &InstrumentationScope) -> bool {
    !scope.name.is_empty()
        && scope.attributes.is_empty()
        && scope.version.is_empty()
        && scope.dropped_attributes_count == 0
}

fn attributes(items: &[KeyValue]) -> bool {
    fields(items, |_, value| match value {
        Value::BoolValue(_) | Value::IntValue(_) | Value::StringValue(_) => true,
        Value::DoubleValue(number) => number.is_finite(),
        Value::KvlistValue(_) | Value::ArrayValue(_) | Value::BytesValue(_) | Value::StringValueStrindex(_) => false,
    })
}

pub(super) fn valid_span(span: &Span) -> bool {
    !span.name.is_empty()
        && span.trace_id.len() == 16
        && span.span_id.len() == 8
        && matches!(span.parent_span_id.len(), 0 | 8)
        && timestamp(span.start_time_unix_nano)
        && timestamp(span.end_time_unix_nano)
        && span.start_time_unix_nano <= span.end_time_unix_nano
        && span.kind == span::SpanKind::Internal as i32
        && span.status.as_ref().is_some_and(|s| (0..=2).contains(&s.code) && s.message.is_empty())
        && span.trace_state.is_empty()
        && span.links.is_empty()
        && span.flags == 0
        && span.dropped_attributes_count == 0
        && span.dropped_events_count == 0
        && span.dropped_links_count == 0
        && attributes(&span.attributes)
        && span.events.iter().all(|e| !e.name.is_empty() && timestamp(e.time_unix_nano) && attributes(&e.attributes))
}

pub(super) fn valid_metric(item: &Metric) -> bool {
    if item.name.is_empty() || !item.description.is_empty() || !item.metadata.is_empty() {
        return false;
    }
    match &item.data {
        Some(Data::Gauge(gauge)) => matches!(&gauge.data_points[..], [point] if reading(point)),
        Some(Data::Histogram(histogram)) => {
            histogram.aggregation_temporality == AggregationTemporality::Delta as i32
                && matches!(&histogram.data_points[..], [point] if distribution(point))
        }
        Some(Data::Sum(_) | Data::Summary(_) | Data::ExponentialHistogram(_)) | None => false,
    }
}

fn reading(p: &NumberDataPoint) -> bool {
    attributes(&p.attributes)
        && p.exemplars.is_empty()
        && p.flags == 0
        && timestamp(p.time_unix_nano)
        && p.start_time_unix_nano <= p.time_unix_nano
        && matches!(p.value, Some(number_data_point::Value::AsInt(v)) if v >= 0)
}

fn distribution(p: &HistogramDataPoint) -> bool {
    let finite = |v: f64| v.is_finite() && v >= 0.0;
    attributes(&p.attributes)
        && p.exemplars.is_empty()
        && p.flags == 0
        && timestamp(p.time_unix_nano)
        && p.start_time_unix_nano <= p.time_unix_nano
        && p.count > 0
        && p.sum.is_some_and(finite)
        && p.min.is_some_and(finite)
        && p.max.is_some_and(finite)
        && p.min <= p.max
        && p.explicit_bounds.iter().copied().all(finite)
        && p.explicit_bounds.windows(2).all(|w| w[0] < w[1])
        && p.explicit_bounds.len() + 1 == p.bucket_counts.len()
        && p.bucket_counts.iter().copied().try_fold(0_u64, u64::checked_add) == Some(p.count)
}
