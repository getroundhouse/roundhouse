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
    Gauge as Readings, Histogram as Distribution, Metric, ResourceMetrics, ScopeMetrics,
};
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality, data};

use super::Service;
use super::definitions::{self, MetricKind};
use super::routes::{Destinations, ROUTE, Signal};
use super::wire::{resource, scope};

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
        let device = self.1.definitions.metric(&builder.name).is_some_and(|metric| metric.device_wide);
        let gauge = self.0.u64_gauge(builder.name).with_unit(builder.unit.unwrap_or_default()).build();
        Gauge::new(Arc::new(Routed { targets: self.1.clone(), device, inner: gauge }))
    }

    fn f64_histogram(&self, builder: HistogramBuilder<'_, Histogram<f64>>) -> Histogram<f64> {
        let device = self.1.definitions.metric(&builder.name).is_some_and(|metric| metric.device_wide);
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

type Scopes<'a> = BTreeMap<&'a str, Vec<Metric>>;

impl PushMetricExporter for Export {
    fn export(&self, metrics: &data::ResourceMetrics) -> impl Future<Output = OTelSdkResult> + Send {
        let mut groups = BTreeMap::<i64, Scopes>::new();
        for scope in metrics.scope_metrics() {
            for metric in scope.metrics() {
                let Some(known) = self.0.definitions.metric(metric.name()) else { continue };
                if known.scope != scope.scope().name() {
                    continue;
                }
                split(known, Metric::from(metric), &mut groups);
            }
        }
        for (hub, metrics) in groups {
            self.0.send(&[hub], Signal::Metrics, &request(self.0.service, metrics));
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

fn route(attributes: &[Attribute]) -> Option<i64> {
    let [key] = attributes else { return None };
    let Value::IntValue(id) = key.value.as_ref()?.value.as_ref()? else { return None };
    (key.key == ROUTE).then_some(*id)
}

fn split<'a>(known: &'a definitions::Metric, metric: Metric, groups: &mut BTreeMap<i64, Scopes<'a>>) {
    let mut push = |hub, data| {
        let item =
            Metric { name: metric.name.clone(), unit: metric.unit.clone(), data: Some(data), ..Default::default() };
        if approved(known, &item) {
            groups.entry(hub).or_default().entry(&known.scope).or_default().push(item);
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

pub(super) fn request<'a>(service: Service, scopes: impl IntoIterator<Item = (&'a str, Vec<Metric>)>) -> Request {
    let scope_metrics = scopes
        .into_iter()
        .map(|(name, metrics)| ScopeMetrics { scope: Some(scope(name)), metrics, ..Default::default() })
        .collect();
    let group = ResourceMetrics { resource: Some(resource(service)), scope_metrics, ..Default::default() };
    Request { resource_metrics: vec![group] }
}

fn approved(known: &definitions::Metric, item: &Metric) -> bool {
    item.unit == known.unit
        && matches!(
            (known.kind, &item.data),
            (MetricKind::Gauge, Some(Data::Gauge(_))) | (MetricKind::Histogram, Some(Data::Histogram(_)))
        )
        && super::decode::valid_metric(item)
}
