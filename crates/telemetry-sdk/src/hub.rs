//! The hub sees only the instruments and fields approved here. Local logs are independent.

use std::time::Duration;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::{InstrumentationScope, KeyValue, any_value};
use opentelemetry_proto::tonic::metrics::v1::{
    Metric, NumberDataPoint, ResourceMetrics, ScopeMetrics, Sum, metric, number_data_point,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality, data};
use prost::Message as _;

use crate::resident::{CLI, MEMORY, PID, RUN, SCOPE};

/// Maximum size of an encoded OTLP request, before the transport envelope.
pub const MAX_BATCH_BYTES: usize = 64 * 1024;

pub(crate) struct Hub(pub(crate) Box<dyn Fn(Vec<u8>) + Send + Sync>);

impl Hub {
    pub(crate) fn start(self, service: &'static str) {
        opentelemetry::global::set_meter_provider(self.provider(service, Duration::from_secs(1)));
    }

    fn provider(self, service: &'static str, interval: Duration) -> SdkMeterProvider {
        let resource = opentelemetry_sdk::Resource::builder_empty().with_service_name(service).build();
        let reader = PeriodicReader::builder(self).with_interval(interval).build();
        SdkMeterProvider::builder().with_resource(resource).with_reader(reader).build()
    }

    fn enqueue(&self, metrics: &data::ResourceMetrics) -> OTelSdkResult {
        let scopes = metrics.scope_metrics().filter(|scope| scope.scope().name() == SCOPE);
        let mut batch = Vec::new();
        for metric in scopes.flat_map(data::ScopeMetrics::metrics) {
            if metric.name() != MEMORY || metric.unit() != "By" {
                continue;
            }
            let Some(metric::Data::Sum(sum)) = Metric::from(metric).data else { continue };
            for point in &sum.data_points {
                let Some(agent) = agent_memory(metrics.resource(), point, sum.aggregation_temporality) else {
                    continue;
                };
                // The request contains a single repeated protobuf field, so each resource
                // can be encoded directly into the same buffer. Split only between CLIs.
                let request = ExportMetricsServiceRequest { resource_metrics: vec![agent] };
                let size = request.encoded_len();
                if size > MAX_BATCH_BYTES {
                    return Err(OTelSdkError::InternalFailure("agent metric exceeds the batch size".into()));
                }
                if batch.len() + size > MAX_BATCH_BYTES {
                    (self.0)(std::mem::take(&mut batch));
                }
                request
                    .encode(&mut batch)
                    .map_err(|_| OTelSdkError::InternalFailure("couldn't encode metrics".into()))?;
            }
        }
        if !batch.is_empty() {
            (self.0)(batch);
        }
        Ok(())
    }
}

impl PushMetricExporter for Hub {
    fn export(&self, metrics: &data::ResourceMetrics) -> impl Future<Output = OTelSdkResult> + Send {
        std::future::ready(self.enqueue(metrics))
    }

    fn temporality(&self) -> Temporality {
        Temporality::Cumulative
    }

    fn force_flush(&self) -> OTelSdkResult {
        Ok(())
    }

    fn shutdown_with_timeout(&self, _: Duration) -> OTelSdkResult {
        Ok(())
    }
}

/// One resource per observed CLI. Discard unlabeled SDK overflow points and
/// rebuild the point without exemplars, descriptions or other free text.
fn agent_memory(
    service: &opentelemetry_sdk::Resource,
    point: &NumberDataPoint,
    temporality: i32,
) -> Option<ResourceMetrics> {
    let Some(number_data_point::Value::AsInt(bytes)) = point.value else { return None };
    let mut resource = Resource::from(service);
    for key in [PID, RUN, CLI] {
        let id = point.attributes.iter().find(|a| a.key == key)?;
        let any_value::Value::IntValue(n) = id.value.as_ref()?.value.as_ref()? else { return None };
        resource.attributes.push(KeyValue::from(&opentelemetry::KeyValue::new(key, *n)));
    }
    let reading = NumberDataPoint {
        start_time_unix_nano: point.start_time_unix_nano,
        time_unix_nano: point.time_unix_nano,
        value: Some(number_data_point::Value::AsInt(bytes)),
        ..Default::default()
    };
    let sum = Sum { data_points: vec![reading], aggregation_temporality: temporality, is_monotonic: false };
    let metric =
        Metric { name: MEMORY.into(), unit: "By".into(), data: Some(metric::Data::Sum(sum)), ..Default::default() };
    let scope = InstrumentationScope { name: SCOPE.into(), ..Default::default() };
    let scope = ScopeMetrics { scope: Some(scope), metrics: vec![metric], ..Default::default() };
    Some(ResourceMetrics { resource: Some(resource), scope_metrics: vec![scope], ..Default::default() })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use opentelemetry::metrics::MeterProvider as _;
    use opentelemetry_proto::tonic::metrics::v1::AggregationTemporality;
    use parking_lot::Mutex;

    use super::*;
    use crate::AgentMemory;

    #[test]
    fn each_collection_reports_only_the_current_clis_and_no_unapproved_metrics() {
        let (send, batches) = mpsc::channel();
        let hub = Hub(Box::new(move |batch| send.send(batch).unwrap()));
        let provider = hub.provider("test-worker", Duration::from_secs(3600));
        let meter = provider.meter(SCOPE);
        let agents = Arc::new(Mutex::new(Vec::new()));
        let observed = agents.clone();
        AgentMemory::register(&meter, move || std::mem::take(&mut *observed.lock()));
        let other = meter.u64_counter("unapproved").build();
        other.add(1, &[opentelemetry::KeyValue::new("text", "private")]);
        let collect = |values| {
            *agents.lock() = values;
            provider.force_flush().unwrap();
            let bytes = batches.try_recv().unwrap();
            let request = ExportMetricsServiceRequest::decode(bytes.as_slice()).unwrap();
            let decoded = crate::memory_processes(&bytes).unwrap();
            assert_eq!(decoded.len(), request.resource_metrics.len());
            let mut invalid = request.clone();
            invalid.resource_metrics.push(invalid.resource_metrics[0].clone());
            assert!(crate::memory_processes(&invalid.encode_to_vec()).is_none());
            invalid.resource_metrics.pop();
            let attributes = &mut invalid.resource_metrics[0].resource.as_mut().unwrap().attributes;
            attributes.push(attributes.iter().find(|a| a.key == RUN).unwrap().clone());
            assert!(crate::memory_processes(&invalid.encode_to_vec()).is_none());
            let mut invalid = request.clone();
            invalid.resource_metrics[0].scope_metrics[0].metrics[0].unit = "s".into();
            assert!(crate::memory_processes(&invalid.encode_to_vec()).is_none());
            let mut points: Vec<_> = request.resource_metrics.iter().map(point).collect();
            points.sort_unstable();
            points
        };

        let agent = |run, cli, pid, resident_bytes| AgentMemory { run, cli, pid, resident_bytes };
        let first = collect(vec![agent(7, 1, 11, 8000), agent(8, 1, 12, 4000)]);
        let replaced = collect(vec![agent(7, 2, 11, 3000), agent(8, 1, 12, 5000)]);
        let alone = collect(vec![agent(8, 1, 12, 1000)]);
        provider.force_flush().unwrap();

        assert_eq!(first, [(7, 1, 11, 8000), (8, 1, 12, 4000)]);
        assert_eq!(replaced, [(7, 2, 11, 3000), (8, 1, 12, 5000)]);
        assert_eq!(alone, [(8, 1, 12, 1000)]);
        assert!(batches.try_recv().is_err());
        provider.shutdown().unwrap();
    }

    #[test]
    fn a_large_collection_splits_between_agents_without_losing_any_readings() {
        let (send, batches) = mpsc::channel();
        let hub = Hub(Box::new(move |batch| send.send(batch).unwrap()));
        let provider = hub.provider("test-worker", Duration::from_secs(3600));
        AgentMemory::register(&provider.meter(SCOPE), || {
            (1..=500).map(|pid| AgentMemory { run: u64::from(pid), cli: 1, pid, resident_bytes: 1024 }).collect()
        });

        provider.force_flush().unwrap();

        let mut ids = Vec::new();
        for batch in batches.try_iter() {
            assert!(batch.len() <= MAX_BATCH_BYTES);
            let request = ExportMetricsServiceRequest::decode(batch.as_slice()).unwrap();
            ids.extend(request.resource_metrics.iter().map(|agent| point(agent).0));
        }
        ids.sort_unstable();
        assert_eq!(ids, (1..=500).collect::<Vec<_>>());
        provider.shutdown().unwrap();
    }

    fn point(agent: &ResourceMetrics) -> (i64, i64, i64, i64) {
        let resource = agent.resource.as_ref().unwrap();
        let field = |name| {
            let attribute = resource.attributes.iter().find(|a| a.key == name).unwrap();
            attribute.value.as_ref().unwrap().value.as_ref().unwrap()
        };
        let number = |name| {
            let any_value::Value::IntValue(n) = field(name) else { panic!("missing {name}") };
            *n
        };
        assert_eq!(resource.attributes.len(), 4);
        assert_eq!(field("service.name"), &any_value::Value::StringValue("test-worker".into()));
        let [scope] = agent.scope_metrics.as_slice() else { panic!("{agent:?}") };
        let [metric] = scope.metrics.as_slice() else { panic!("{scope:?}") };
        assert_eq!(metric.name, "process.memory.usage");
        assert_eq!(metric.unit, "By");
        let Some(metric::Data::Sum(sum)) = &metric.data else { panic!("{metric:?}") };
        assert_eq!(sum.aggregation_temporality(), AggregationTemporality::Cumulative);
        assert!(!sum.is_monotonic);
        let [reading] = sum.data_points.as_slice() else { panic!("{sum:?}") };
        assert!(reading.attributes.is_empty());
        assert!(reading.exemplars.is_empty());
        assert!(reading.time_unix_nano > 0);
        let Some(number_data_point::Value::AsInt(bytes)) = reading.value else { panic!("{reading:?}") };
        (number(RUN), number(CLI), number(PID), bytes)
    }
}
