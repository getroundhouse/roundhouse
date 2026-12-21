//! Keep only typed measurements and identities. The hub gets the source from the link.

use std::collections::HashSet;
use std::time::Duration;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::{AggregationTemporality, ResourceMetrics, metric, number_data_point};
use prost::Message as _;

use crate::process::{CLI, CPU, MEMORY, MODE, PID, ROLE, RUN, SCOPE};
use crate::{MAX_BATCH_BYTES, ProcessRole, ProcessSample};

/// Each process has one observation time in Unix nanoseconds. Reject the whole batch
/// if any process or reading is ambiguous. The caller checks which roles the link admits.
pub fn process_samples(bytes: &[u8]) -> Option<Vec<(i64, ProcessSample)>> {
    if bytes.is_empty() || bytes.len() > MAX_BATCH_BYTES {
        return None;
    }
    let request = ExportMetricsServiceRequest::decode(bytes).ok()?;
    let mut runs = HashSet::new();
    let mut sources = HashSet::new();
    let mut samples = Vec::with_capacity(request.resource_metrics.len());
    for resource in request.resource_metrics {
        let (observed, sample) = process(&resource)?;
        let unique = match sample.role {
            ProcessRole::Agent { run, .. } => runs.insert(run),
            ProcessRole::Hub | ProcessRole::Worker => sources.insert(sample.role),
        };
        if !unique {
            return None;
        }
        samples.push((observed, sample));
    }
    (!samples.is_empty()).then_some(samples)
}

fn process(resource: &ResourceMetrics) -> Option<(i64, ProcessSample)> {
    let [scope] = resource.scope_metrics.as_slice() else { return None };
    let legacy = match scope.scope.as_ref()?.name.as_str() {
        SCOPE => false,
        "roundhouse.agent" => true,
        _ => return None,
    };
    let (role, pid) = identity(&resource.resource.as_ref()?.attributes, legacy)?;
    let mut sample = ProcessSample { role, pid, resident_bytes: None, cpu: None };
    let mut observed = None;
    for metric in &scope.metrics {
        let metric::Data::Sum(sum) = metric.data.as_ref()? else { return None };
        if sum.aggregation_temporality() != AggregationTemporality::Cumulative {
            return None;
        }
        for point in &sum.data_points {
            let time = i64::try_from(point.time_unix_nano).ok()?;
            if time == 0
                || point.flags != 0
                || point.start_time_unix_nano > point.time_unix_nano
                || *observed.get_or_insert(time) != time
            {
                return None;
            }
        }
        match (metric.name.as_str(), metric.unit.as_str(), sum.is_monotonic, sum.data_points.as_slice()) {
            (MEMORY, "By", false, [point]) if sample.resident_bytes.is_none() && point.attributes.is_empty() => {
                let number_data_point::Value::AsInt(bytes) = point.value? else { return None };
                sample.resident_bytes = Some(u64::try_from(bytes).ok()?);
            }
            (CPU, "s", true, [a, b]) if !legacy && sample.cpu.is_none() => {
                let mut user = None;
                let mut system = None;
                for point in [a, b] {
                    let [attribute] = point.attributes.as_slice() else { return None };
                    let number_data_point::Value::AsDouble(seconds) = point.value? else { return None };
                    let time = Duration::try_from_secs_f64(seconds).ok()?;
                    match mode(attribute)? {
                        "user" => user = Some(time),
                        "system" => system = Some(time),
                        _ => return None,
                    }
                }
                sample.cpu = Some((user?, system?));
            }
            _ => return None,
        }
    }
    Some((observed?, sample))
}

pub(crate) fn mode(attribute: &KeyValue) -> Option<&str> {
    let Value::StringValue(mode) = attribute.value.as_ref()?.value.as_ref()? else { return None };
    (attribute.key == MODE).then_some(mode)
}

/// Extra resource attributes are descriptive. A repeated identity field makes attribution ambiguous.
pub(crate) fn identity(attributes: &[KeyValue], legacy: bool) -> Option<(ProcessRole, u32)> {
    let positive = |attribute: &KeyValue| {
        let Value::IntValue(n) = attribute.value.as_ref()?.value.as_ref()? else { return None };
        (*n > 0).then_some(*n)
    };
    let mut pid = None;
    let mut run = None;
    let mut cli = None;
    let mut role = legacy.then_some("agent");
    for attribute in attributes {
        match attribute.key.as_str() {
            PID if pid.is_none() => pid = Some(u32::try_from(positive(attribute)?).ok()?),
            RUN if run.is_none() => run = Some(u64::try_from(positive(attribute)?).ok()?),
            CLI if cli.is_none() => cli = Some(u32::try_from(positive(attribute)?).ok()?),
            ROLE if role.is_none() => {
                let Value::StringValue(name) = attribute.value.as_ref()?.value.as_ref()? else { return None };
                role = Some(name.as_str());
            }
            PID | RUN | CLI | ROLE => return None,
            _ => {}
        }
    }
    let role = match (role?, run, cli) {
        ("hub", None, None) => ProcessRole::Hub,
        ("worker", None, None) => ProcessRole::Worker,
        ("agent", Some(run), Some(cli)) => ProcessRole::Agent { run, cli },
        _ => return None,
    };
    Some((role, pid?))
}

#[cfg(test)]
mod tests {
    use opentelemetry_proto::tonic::common::v1::InstrumentationScope;
    use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value::{AsDouble, AsInt};
    use opentelemetry_proto::tonic::metrics::v1::{Metric, NumberDataPoint, ScopeMetrics, Sum};
    use opentelemetry_proto::tonic::resource::v1::Resource;

    use super::*;

    fn attribute(key: &'static str, value: impl Into<opentelemetry::Value>) -> KeyValue {
        KeyValue::from(&opentelemetry::KeyValue::new(key, value))
    }

    fn resource() -> ResourceMetrics {
        let attributes = vec![
            attribute(ROLE, "agent"),
            attribute(RUN, 7_i64),
            attribute(CLI, 1_i64),
            attribute(PID, 22_i64),
            attribute("session_id", "untrusted"),
        ];
        let point = |value, attributes| NumberDataPoint {
            time_unix_nano: 123,
            value: Some(value),
            attributes,
            ..Default::default()
        };
        let metric = |name: &str, unit: &str, is_monotonic, data_points| {
            let sum =
                Sum { data_points, aggregation_temporality: AggregationTemporality::Cumulative.into(), is_monotonic };
            Metric { name: name.into(), unit: unit.into(), data: Some(metric::Data::Sum(sum)), ..Default::default() }
        };
        let metrics = vec![
            metric(MEMORY, "By", false, vec![point(AsInt(42), vec![])]),
            metric(
                CPU,
                "s",
                true,
                vec![
                    point(AsDouble(0.5), vec![attribute(MODE, "system")]),
                    point(AsDouble(2.0), vec![attribute(MODE, "user")]),
                ],
            ),
        ];
        let scope = InstrumentationScope { name: SCOPE.into(), ..Default::default() };
        let scope = ScopeMetrics { scope: Some(scope), metrics, ..Default::default() };
        ResourceMetrics {
            resource: Some(Resource { attributes, ..Default::default() }),
            scope_metrics: vec![scope],
            ..Default::default()
        }
    }

    fn decode(resource_metrics: Vec<ResourceMetrics>) -> Option<Vec<(i64, ProcessSample)>> {
        process_samples(&ExportMetricsServiceRequest { resource_metrics }.encode_to_vec())
    }

    #[test]
    fn mode_names_define_cpu_order_and_older_agents_can_report_memory_alone() {
        let mut legacy = resource();
        legacy.resource.as_mut().unwrap().attributes.remove(0);
        let scope = &mut legacy.scope_metrics[0];
        scope.scope.as_mut().unwrap().name = "roundhouse.agent".into();
        scope.metrics.pop();
        let agent =
            ProcessSample { role: ProcessRole::Agent { run: 7, cli: 1 }, pid: 22, resident_bytes: Some(42), cpu: None };

        assert_eq!(decode(vec![legacy]), Some(vec![(123, agent)]));
        let cpu = Some((Duration::from_secs(2), Duration::from_millis(500)));
        assert_eq!(decode(vec![resource()]), Some(vec![(123, ProcessSample { cpu, ..agent })]));
    }

    #[test]
    fn ambiguous_identities_and_unknown_roles_reject_the_whole_batch() {
        let mut replacement = resource();
        replacement.resource.as_mut().unwrap().attributes[2] = attribute(CLI, 2_i64);
        assert!(decode(vec![resource(), replacement]).is_none());
        for invalid in [attribute(ROLE, "unknown"), attribute(ROLE, "worker"), attribute(ROLE, "hub")] {
            let mut bad = resource();
            bad.resource.as_mut().unwrap().attributes[0] = invalid;
            assert!(decode(vec![bad]).is_none());
        }
        for index in 0..4 {
            let mut bad = resource();
            let fields = &mut bad.resource.as_mut().unwrap().attributes;
            fields.push(fields[index].clone());
            assert!(decode(vec![bad]).is_none());
            let mut bad = resource();
            bad.resource.as_mut().unwrap().attributes.remove(index);
            assert!(decode(vec![bad]).is_none());
        }
    }

    fn change(index: usize, edit: impl FnOnce(&mut Sum)) {
        let mut bad = resource();
        let Some(metric::Data::Sum(sum)) = &mut bad.scope_metrics[0].metrics[index].data else { unreachable!() };
        edit(sum);
        assert!(decode(vec![bad]).is_none());
    }

    #[test]
    fn a_sample_requires_valid_values_at_one_time_and_both_modes_for_cpu() {
        assert!(decode(Vec::new()).is_none());
        assert!(process_samples(&vec![0; MAX_BATCH_BYTES + 1]).is_none());
        let mut empty = resource();
        empty.scope_metrics[0].metrics.clear();
        assert!(decode(vec![empty]).is_none());
        for index in 0..2 {
            let mut bad = resource();
            bad.scope_metrics[0].metrics[index].unit = "ms".into();
            assert!(decode(vec![bad]).is_none());
            let mut bad = resource();
            let metrics = &mut bad.scope_metrics[0].metrics;
            metrics.push(metrics[index].clone());
            assert!(decode(vec![bad]).is_none());
            change(index, |sum| sum.aggregation_temporality = AggregationTemporality::Delta.into());
            change(index, |sum| sum.is_monotonic = !sum.is_monotonic);
            change(index, |sum| sum.data_points[0].flags = 1);
            change(index, |sum| sum.data_points[0].value = None);
            change(index, |sum| sum.data_points.truncate(index));
            for time in [0, 124, u64::MAX] {
                change(index, |sum| sum.data_points[0].time_unix_nano = time);
            }
        }
        for value in [AsDouble(0.0), AsInt(-1)] {
            change(0, |sum| sum.data_points[0].value = Some(value));
        }
        for seconds in [-1.0, f64::INFINITY, f64::NAN, f64::MAX] {
            change(1, |sum| sum.data_points[0].value = Some(AsDouble(seconds)));
        }
        for mode in ["user", "unknown"] {
            change(1, |sum| sum.data_points[0].attributes[0] = attribute(MODE, mode));
        }
    }
}
