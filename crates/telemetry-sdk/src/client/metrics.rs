//! A gauge loses its earlier value and a histogram combines observations
//! before export. Add an opaque pairing number at record time and remove it
//! when splitting a collection into one OTLP request per hub.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use opentelemetry::metrics::{
    Gauge, Histogram, HistogramBuilder, InstrumentBuilder, InstrumentProvider, Meter, MeterProvider, SyncInstrument,
};
use opentelemetry::{Context, InstrumentationScope, KeyValue};
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest as Request;
use opentelemetry_proto::tonic::common::v1::KeyValue as Attribute;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Gauge as Readings, Histogram as Distribution, HistogramDataPoint, Metric, NumberDataPoint,
    ResourceMetrics, ScopeMetrics, number_data_point,
};
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality, data};

use super::routes::{Destinations, ROUTE, Signal};
use super::wire::{decode, resource, scope, timestamp};

const READY: &str = "dictation.model.time_to_ready";
const INFERENCE: &str = "dictation.inference.duration";

pub(super) fn provider(destinations: Arc<Destinations>) -> SdkMeterProvider {
    let reader = PeriodicReader::builder(Export(destinations)).with_interval(Duration::from_millis(100)).build();
    SdkMeterProvider::builder().with_reader(reader).build()
}

pub(super) struct Meters(pub SdkMeterProvider, pub Arc<Destinations>);

impl MeterProvider for Meters {
    fn meter_with_scope(&self, scope: InstrumentationScope) -> Meter {
        Meter::new(Arc::new(Instruments(self.0.meter_with_scope(scope), self.1.clone())))
    }
}

struct Instruments(Meter, Arc<Destinations>);

impl InstrumentProvider for Instruments {
    fn u64_gauge(&self, builder: InstrumentBuilder<'_, Gauge<u64>>) -> Gauge<u64> {
        let gauge = self.0.u64_gauge(builder.name).with_unit(builder.unit.unwrap_or_default()).build();
        Gauge::new(Arc::new(Routed { targets: self.1.clone(), device: false, inner: gauge }))
    }

    fn f64_histogram(&self, builder: HistogramBuilder<'_, Histogram<f64>>) -> Histogram<f64> {
        let device = builder.name == READY;
        let histogram = self.0.f64_histogram(builder.name).with_unit(builder.unit.unwrap_or_default()).build();
        Histogram::new(Arc::new(Routed { targets: self.1.clone(), device, inner: histogram }))
    }
}

struct Routed<I> {
    targets: Arc<Destinations>,
    device: bool,
    inner: I,
}

impl<I> Routed<I> {
    fn record(&self, mut record: impl FnMut(&[KeyValue])) {
        for route in self.targets.targets(&Context::current(), self.device) {
            record(&[KeyValue::new(ROUTE, route)]);
        }
    }
}

impl SyncInstrument<u64> for Routed<Gauge<u64>> {
    fn measure(&self, value: u64, _: &[KeyValue]) {
        self.record(|attributes| self.inner.record(value, attributes));
    }
}

impl SyncInstrument<f64> for Routed<Histogram<f64>> {
    fn measure(&self, value: f64, _: &[KeyValue]) {
        self.record(|attributes| self.inner.record(value, attributes));
    }
}

struct Export(Arc<Destinations>);

impl PushMetricExporter for Export {
    fn export(&self, metrics: &data::ResourceMetrics) -> impl Future<Output = OTelSdkResult> + Send {
        let mut groups = BTreeMap::<i64, Vec<Metric>>::new();
        for scope in metrics.scope_metrics() {
            for metric in scope.metrics() {
                if instrument(metric.name()) != scope.scope().name() {
                    continue;
                }
                split(Metric::from(metric), &mut groups);
            }
        }
        for (hub, metrics) in groups {
            self.0.send(&[hub], Signal::Metrics, &request(metrics));
        }
        std::future::ready(Ok(()))
    }

    fn temporality(&self) -> Temporality {
        Temporality::Delta
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
        Ok(())
    }
}

fn instrument(name: &str) -> &'static str {
    if name == INFERENCE { "model-asr-nemotron" } else { "dictation" }
}

fn route(attributes: &[Attribute]) -> Option<i64> {
    let [key] = attributes else { return None };
    let Value::IntValue(id) = key.value.as_ref()?.value.as_ref()? else { return None };
    (key.key == ROUTE).then_some(*id)
}

fn split(metric: Metric, groups: &mut BTreeMap<i64, Vec<Metric>>) {
    let mut push = |hub, data| {
        let item =
            Metric { name: metric.name.clone(), unit: metric.unit.clone(), data: Some(data), ..Default::default() };
        if approved(&item) {
            groups.entry(hub).or_default().push(item);
        }
    };
    match metric.data {
        Some(Data::Gauge(gauge)) => {
            for mut point in gauge.data_points {
                if let Some(id) = route(&point.attributes) {
                    point.attributes.clear();
                    point.exemplars.clear();
                    push(id, Data::Gauge(Readings { data_points: vec![point] }));
                }
            }
        }
        Some(Data::Histogram(histogram)) => {
            for mut point in histogram.data_points {
                if let Some(id) = route(&point.attributes) {
                    point.attributes.clear();
                    point.exemplars.clear();
                    push(
                        id,
                        Data::Histogram(Distribution {
                            data_points: vec![point],
                            aggregation_temporality: histogram.aggregation_temporality,
                        }),
                    );
                }
            }
        }
        _ => {}
    }
}

pub(super) fn request(metrics: Vec<Metric>) -> Request {
    let mut scopes = BTreeMap::<_, Vec<_>>::new();
    for item in metrics {
        scopes.entry(instrument(&item.name)).or_default().push(item);
    }
    let scope_metrics = scopes
        .into_iter()
        .map(|(name, metrics)| ScopeMetrics { scope: Some(scope(name)), metrics, ..Default::default() })
        .collect();
    let group = ResourceMetrics { resource: Some(resource()), scope_metrics, ..Default::default() };
    Request { resource_metrics: vec![group] }
}

pub fn approved_metrics(bytes: &[u8]) -> bool {
    let Some(batch) = decode::<Request>(bytes) else { return false };
    let metrics: Vec<_> =
        batch.resource_metrics.iter().flat_map(|r| &r.scope_metrics).flat_map(|s| &s.metrics).cloned().collect();
    !metrics.is_empty() && metrics.iter().all(approved) && batch == request(metrics)
}

fn approved(item: &Metric) -> bool {
    if !item.description.is_empty() || !item.metadata.is_empty() {
        return false;
    }
    match (item.name.as_str(), item.unit.as_str(), &item.data) {
        (
            "dictation.audio.received"
            | "dictation.audio.processed"
            | "dictation.audio.backlog"
            | "dictation.transcript.age",
            "ms",
            Some(Data::Gauge(gauge)),
        )
        | ("dictation.microphone.peak", "%", Some(Data::Gauge(gauge))) => {
            matches!(&gauge.data_points[..], [point] if reading(point))
        }
        (READY | INFERENCE, "ms", Some(Data::Histogram(histogram))) => {
            histogram.aggregation_temporality == AggregationTemporality::Delta as i32
                && matches!(&histogram.data_points[..], [point] if distribution(point))
        }
        _ => false,
    }
}

fn reading(p: &NumberDataPoint) -> bool {
    p.attributes.is_empty()
        && p.exemplars.is_empty()
        && p.flags == 0
        && timestamp(p.time_unix_nano)
        && p.start_time_unix_nano <= p.time_unix_nano
        && matches!(p.value, Some(number_data_point::Value::AsInt(v)) if v >= 0)
}

fn distribution(p: &HistogramDataPoint) -> bool {
    let finite = |v: f64| v.is_finite() && v >= 0.0;
    p.attributes.is_empty()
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
