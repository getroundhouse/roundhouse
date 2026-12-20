//! Check the resource identities before flattening OTLP. Flattening combines
//! repeated keys, so an ambiguous identity would look like a valid one.

use std::collections::HashSet;

use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::{AggregationTemporality, ResourceMetrics, metric};
use prost::Message as _;

use crate::MAX_METRIC_BYTES;
use crate::resident::{CLI, MEMORY, PID, RUN, SCOPE};

pub struct ProcessIdentity {
    pub run: u64,
    pub cli: u32,
    pub pid: u32,
}

/// A memory export has one sum point per resource and one resource per run.
/// Return the identities in wire order so the hub can authorize the matching
/// Arrow rows without taking any free-form attributes from the worker.
pub fn memory_processes(bytes: &[u8]) -> Option<Vec<ProcessIdentity>> {
    if bytes.is_empty() || bytes.len() > MAX_METRIC_BYTES {
        return None;
    }
    let request = ExportMetricsServiceRequest::decode(bytes).ok()?;
    let mut runs = HashSet::new();
    let mut processes = Vec::with_capacity(request.resource_metrics.len());
    for resource in request.resource_metrics {
        let process = identity(&resource)?;
        if !runs.insert(process.run) {
            return None;
        }
        processes.push(process);
    }
    (!processes.is_empty()).then_some(processes)
}

fn identity(resource: &ResourceMetrics) -> Option<ProcessIdentity> {
    let attributes = &resource.resource.as_ref()?.attributes;
    let positive = |key| {
        let mut matches = attributes.iter().filter(|kv| kv.key == key);
        let Value::IntValue(n) = matches.next()?.value.as_ref()?.value.as_ref()? else { return None };
        (*n > 0 && matches.next().is_none()).then_some(*n)
    };
    let [scope] = resource.scope_metrics.as_slice() else { return None };
    let [metric] = scope.metrics.as_slice() else { return None };
    if scope.scope.as_ref()?.name != SCOPE || metric.name != MEMORY || metric.unit != "By" {
        return None;
    }
    let metric::Data::Sum(sum) = metric.data.as_ref()? else { return None };
    let [point] = sum.data_points.as_slice() else { return None };
    if sum.is_monotonic
        || sum.aggregation_temporality() != AggregationTemporality::Cumulative
        || point.flags != 0
        || point.time_unix_nano == 0
        || !point.attributes.is_empty()
    {
        return None;
    }
    Some(ProcessIdentity {
        run: u64::try_from(positive(RUN)?).ok()?,
        cli: u32::try_from(positive(CLI)?).ok()?,
        pid: u32::try_from(positive(PID)?).ok()?,
    })
}
