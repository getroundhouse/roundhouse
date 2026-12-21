//! The hub sees only the instruments and fields approved here. Local logs are independent.

use std::collections::HashMap;
use std::time::Duration;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::{InstrumentationScope, KeyValue};
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Metric, NumberDataPoint, ResourceMetrics, ScopeMetrics, Sum, metric, number_data_point,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use opentelemetry_sdk::error::{OTelSdkError, OTelSdkResult};
use opentelemetry_sdk::metrics::exporter::PushMetricExporter;
use opentelemetry_sdk::metrics::{PeriodicReader, SdkMeterProvider, Temporality, data};
use prost::Message as _;

use crate::ProcessRole;
use crate::process::{CPU, MEMORY, MODE, SCOPE};
use crate::received::{identity, mode};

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
        let mut batch = Vec::new();
        for ((role, pid), readings) in processes(metrics) {
            let Some(resource) = readings.resource(metrics.resource(), role, pid) else { continue };
            // The request contains one repeated field. Appending the encoded resources
            // keeps every process together, even when a collection spans several batches.
            let request = ExportMetricsServiceRequest { resource_metrics: vec![resource] };
            let size = request.encoded_len();
            if size > MAX_BATCH_BYTES {
                return Err(OTelSdkError::InternalFailure("process metrics exceed the batch size".into()));
            }
            if batch.len() + size > MAX_BATCH_BYTES {
                (self.0)(std::mem::take(&mut batch));
            }
            request.encode(&mut batch).map_err(|_| OTelSdkError::InternalFailure("couldn't encode metrics".into()))?;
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

#[derive(Default)]
struct Readings {
    observed: u64,
    memory: Option<NumberDataPoint>,
    user: Option<NumberDataPoint>,
    system: Option<NumberDataPoint>,
}

fn processes(metrics: &data::ResourceMetrics) -> HashMap<(ProcessRole, u32), Readings> {
    let mut processes = HashMap::new();
    let scopes = metrics.scope_metrics().filter(|scope| scope.scope().name() == SCOPE);
    for metric in scopes.flat_map(data::ScopeMetrics::metrics) {
        if !matches!((metric.name(), metric.unit()), (MEMORY, "By") | (CPU, "s")) {
            continue;
        }
        let Some(metric::Data::Sum(sum)) = Metric::from(metric).data else { continue };
        for point in sum.data_points {
            // The SDK's overflow point has no process identity.
            let Some(key) = identity(&point.attributes, false) else { continue };
            let readings = processes.entry(key).or_insert_with(Readings::default);
            // Both instruments read the same snapshot. The SDK timestamps their sums separately.
            readings.observed = readings.observed.max(point.time_unix_nano);
            let mut reading = NumberDataPoint {
                start_time_unix_nano: point.start_time_unix_nano,
                value: point.value,
                ..Default::default()
            };
            match (metric.name(), point.value) {
                (MEMORY, Some(number_data_point::Value::AsInt(bytes))) if bytes >= 0 => readings.memory = Some(reading),
                (CPU, Some(number_data_point::Value::AsDouble(seconds))) if seconds >= 0.0 && seconds.is_finite() => {
                    let (slot, name) = match point.attributes.iter().find_map(mode) {
                        Some("user") => (&mut readings.user, "user"),
                        Some("system") => (&mut readings.system, "system"),
                        _ => continue,
                    };
                    reading.attributes.push(KeyValue::from(&opentelemetry::KeyValue::new(MODE, name)));
                    *slot = Some(reading);
                }
                _ => {}
            }
        }
    }
    processes
}

impl Readings {
    fn resource(self, service: &opentelemetry_sdk::Resource, role: ProcessRole, pid: u32) -> Option<ResourceMetrics> {
        let mut metrics = Vec::new();
        if let Some(memory) = self.memory {
            metrics.push(sum(MEMORY, "By", self.observed, vec![memory]));
        }
        if let (Some(user), Some(system)) = (self.user, self.system) {
            metrics.push(sum(CPU, "s", self.observed, vec![user, system]));
        }
        if metrics.is_empty() {
            return None;
        }
        let mut resource = Resource::from(service);
        resource.attributes.extend(role.attributes(pid)?.iter().map(KeyValue::from));
        let scope = InstrumentationScope { name: SCOPE.into(), ..Default::default() };
        let scope = ScopeMetrics { scope: Some(scope), metrics, ..Default::default() };
        Some(ResourceMetrics { resource: Some(resource), scope_metrics: vec![scope], ..Default::default() })
    }
}

fn sum(name: &str, unit: &str, observed: u64, mut data_points: Vec<NumberDataPoint>) -> Metric {
    for point in &mut data_points {
        point.time_unix_nano = observed;
    }
    let sum = Sum {
        data_points,
        aggregation_temporality: AggregationTemporality::Cumulative.into(),
        is_monotonic: name == CPU,
    };
    Metric { name: name.into(), unit: unit.into(), data: Some(metric::Data::Sum(sum)), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, mpsc};

    use opentelemetry::metrics::MeterProvider as _;
    use parking_lot::Mutex;

    use super::*;
    use crate::process::{CLI, PID, ROLE, RUN};
    use crate::{ProcessSample, process_samples};

    fn provider() -> (SdkMeterProvider, mpsc::Receiver<Vec<u8>>) {
        let (send, batches) = mpsc::channel();
        let hub = Hub(Box::new(move |batch| send.send(batch).unwrap()));
        (hub.provider("test-worker", Duration::from_secs(3600)), batches)
    }

    fn agent(pid: u32) -> ProcessSample {
        ProcessSample {
            role: ProcessRole::Agent { run: u64::from(pid), cli: 1 },
            pid,
            resident_bytes: Some(u64::from(pid) * 1024),
            cpu: Some((Duration::from_millis(1250), Duration::from_millis(500))),
        }
    }

    #[test]
    fn a_collection_reads_once_and_reports_only_current_processes_and_available_counters() {
        let (provider, batches) = provider();
        let meter = provider.meter(SCOPE);
        let samples = Arc::new(Mutex::new(Vec::new()));
        let observed = samples.clone();
        ProcessSample::register(&meter, move || std::mem::take(&mut *observed.lock()));
        let collect = |mut values: Vec<ProcessSample>| {
            *samples.lock() = values.clone();
            provider.force_flush().unwrap();
            let bytes = batches.try_recv().unwrap();
            let mut decoded: Vec<_> = process_samples(&bytes).unwrap().into_iter().map(|(_, sample)| sample).collect();
            decoded.sort_by_key(|sample| sample.pid);
            values.sort_by_key(|sample| sample.pid);
            assert_eq!(decoded, values);
            assert!(batches.try_recv().is_err());
        };

        let worker = ProcessSample { role: ProcessRole::Worker, ..agent(1) };
        let replacement = ProcessSample { role: ProcessRole::Agent { run: 7, cli: 2 }, ..agent(7) };
        collect(vec![worker, agent(7), agent(8)]);
        collect(vec![worker, replacement, ProcessSample { cpu: None, ..agent(8) }]);
        collect(vec![worker, ProcessSample { resident_bytes: None, ..replacement }]);
        collect(vec![worker]);
        collect(vec![ProcessSample { role: ProcessRole::Hub, ..agent(1) }]);

        *samples.lock() = vec![ProcessSample { cpu: None, resident_bytes: None, ..agent(7) }];
        provider.force_flush().unwrap();
        assert!(batches.try_recv().is_err());
        provider.shutdown().unwrap();
    }

    #[test]
    fn only_service_and_process_identity_reach_the_resource_and_only_cpu_mode_reaches_the_points() {
        let (provider, batches) = provider();
        let meter = provider.meter(SCOPE);
        ProcessSample::register(&meter, || vec![agent(7)]);
        let other = meter.u64_counter("unapproved").build();
        other.add(1, &[opentelemetry::KeyValue::new("text", "private")]);

        provider.force_flush().unwrap();

        let bytes = batches.try_recv().unwrap();
        let request = ExportMetricsServiceRequest::decode(bytes.as_slice()).unwrap();
        let [resource] = request.resource_metrics.as_slice() else { panic!("expected one process") };
        let attributes = &resource.resource.as_ref().unwrap().attributes;
        let mut keys: Vec<_> = attributes.iter().map(|attribute| attribute.key.as_str()).collect();
        keys.sort_unstable();
        assert_eq!(keys, [PID, CLI, ROLE, RUN, "service.name"]);
        assert!(attributes.contains(&KeyValue::from(&opentelemetry::KeyValue::new("service.name", "test-worker"))));
        let [scope] = resource.scope_metrics.as_slice() else { panic!("expected one scope") };
        assert_eq!(scope.scope.as_ref().unwrap().name, "roundhouse.process");
        let [memory, cpu] = scope.metrics.as_slice() else { panic!("expected memory and CPU time") };
        assert_eq!(memory.name, "process.memory.usage");
        assert_eq!(cpu.name, "process.cpu.time");
        let Some(metric::Data::Sum(memory)) = &memory.data else { panic!("expected memory sum") };
        let Some(metric::Data::Sum(cpu)) = &cpu.data else { panic!("expected CPU sum") };
        assert!(memory.data_points[0].attributes.is_empty());
        assert!(memory.data_points[0].exemplars.is_empty());
        for (point, mode) in cpu.data_points.iter().zip(["user", "system"]) {
            assert_eq!(point.attributes, [KeyValue::from(&opentelemetry::KeyValue::new("cpu.mode", mode))]);
            assert!(point.exemplars.is_empty());
        }
        provider.shutdown().unwrap();
    }

    #[test]
    fn a_large_collection_splits_between_processes_without_losing_any_readings() {
        let (provider, batches) = provider();
        ProcessSample::register(&provider.meter(SCOPE), || (1..=500).map(agent).collect());

        provider.force_flush().unwrap();

        let mut samples = Vec::new();
        let mut count = 0;
        for batch in batches.try_iter() {
            count += 1;
            assert!(batch.len() <= MAX_BATCH_BYTES);
            samples.extend(process_samples(&batch).unwrap().into_iter().map(|(_, sample)| sample));
        }
        assert!(count > 1);
        samples.sort_by_key(|sample| sample.pid);
        assert_eq!(samples, (1..=500).map(agent).collect::<Vec<_>>());
        provider.shutdown().unwrap();
    }
}
