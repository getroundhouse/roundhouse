use std::sync::Arc;

use duckdb::Connection;
use duckdb::arrow::array::{
    Float64Array, Float64Builder, Int64Array, ListBuilder, StringArray, UInt64Array, UInt64Builder,
};
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value;
use prost::Message as _;

use super::columns::{Fields, Rows};

#[derive(Default)]
struct Points<'a> {
    names: Vec<&'a str>,
    units: Vec<&'a str>,
    starts: Vec<i64>,
    times: Vec<i64>,
    fields: Fields<'a>,
    gauges: Vec<Option<u64>>,
    counts: Vec<u64>,
    sums: Vec<Option<f64>>,
    minimum: Vec<Option<f64>>,
    maximum: Vec<Option<f64>>,
    bounds: ListBuilder<Float64Builder>,
    buckets: ListBuilder<UInt64Builder>,
    weights: Vec<u64>,
}

impl Rows<'_> {
    pub(super) fn metrics(&self, db: &Connection) -> duckdb::Result<Option<u64>> {
        let Ok(mut request) = ExportMetricsServiceRequest::decode(self.batch.otlp.as_slice()) else { return Ok(None) };
        let mut points = Points::default();
        for metric in
            request.resource_metrics.iter_mut().flat_map(|r| &mut r.scope_metrics).flat_map(|s| &mut s.metrics)
        {
            let Some(data) = metric.data.as_mut() else { return Ok(None) };
            if points.push(self, &metric.name, &metric.unit, data).is_none() {
                return Ok(None);
            }
        }
        self.append(
            db,
            "client_metrics",
            points.weights,
            vec![
                ("name", Arc::new(StringArray::from(points.names))),
                ("unit", Arc::new(StringArray::from(points.units))),
                ("start_ns", Arc::new(Int64Array::from(points.starts))),
                ("observed_ns", Arc::new(Int64Array::from(points.times))),
                ("attributes", points.fields.array()?),
                ("gauge", Arc::new(UInt64Array::from(points.gauges))),
                ("readings", Arc::new(UInt64Array::from(points.counts))),
                ("histogram_sum", Arc::new(Float64Array::from(points.sums))),
                ("histogram_min", Arc::new(Float64Array::from(points.minimum))),
                ("histogram_max", Arc::new(Float64Array::from(points.maximum))),
                ("bounds", Arc::new(points.bounds.finish())),
                ("buckets", Arc::new(points.buckets.finish())),
            ],
        )
    }
}

impl<'a> Points<'a> {
    fn push(&mut self, rows: &Rows<'_>, name: &'a str, unit: &'a str, data: &'a mut Data) -> Option<()> {
        let base = name.len() + unit.len() + 80;
        match data {
            Data::Gauge(gauge) => {
                for p in &mut gauge.data_points {
                    let Value::AsInt(value) = p.value? else { return None };
                    self.names.push(name);
                    self.units.push(unit);
                    self.starts.push(p.start_time_unix_nano.cast_signed());
                    self.times.push(p.time_unix_nano.cast_signed());
                    self.weights.push(rows.weight(base + self.fields.push(&mut p.attributes)?));
                    self.gauges.push(Some(value.cast_unsigned()));
                    self.counts.push(1);
                    self.sums.push(None);
                    self.minimum.push(None);
                    self.maximum.push(None);
                    self.bounds.append(true);
                    self.buckets.append(true);
                }
            }
            Data::Histogram(histogram) => {
                for p in &mut histogram.data_points {
                    self.names.push(name);
                    self.units.push(unit);
                    self.starts.push(p.start_time_unix_nano.cast_signed());
                    self.times.push(p.time_unix_nano.cast_signed());
                    let bytes = 8 * (p.explicit_bounds.len() + p.bucket_counts.len());
                    self.weights.push(rows.weight(base + bytes + self.fields.push(&mut p.attributes)?));
                    self.gauges.push(None);
                    self.counts.push(p.count);
                    self.sums.push(p.sum);
                    self.minimum.push(p.min);
                    self.maximum.push(p.max);
                    self.bounds.values().append_slice(&p.explicit_bounds);
                    self.bounds.append(true);
                    self.buckets.values().append_slice(&p.bucket_counts);
                    self.buckets.append(true);
                }
            }
            Data::Sum(_) | Data::Summary(_) | Data::ExponentialHistogram(_) => return None,
        }
        Some(())
    }
}
