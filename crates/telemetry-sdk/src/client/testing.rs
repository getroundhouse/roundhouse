//! Synthetic client batches for exercising the transport and storage paths.
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::logs::v1::LogRecord;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Gauge, Histogram, HistogramDataPoint, Metric, NumberDataPoint, number_data_point,
};
use opentelemetry_proto::tonic::trace::v1::{Span, Status, span};
use prost::Message as _;

use super::{Service, logs, metrics, traces};

const TIME: u64 = 1_800_000_000_000_000_000;

pub fn logs(event: &str, field: &str) -> Vec<u8> {
    logs::request(
        Service::IOS,
        LogRecord {
            event_name: event.into(),
            time_unix_nano: TIME,
            severity_number: 9,
            attributes: vec![KeyValue::from(&opentelemetry::KeyValue::new(field.to_owned(), 1200_i64))],
            trace_id: vec![1; 16],
            span_id: vec![3; 8],
            ..Default::default()
        },
    )
    .encode_to_vec()
}

pub fn traces(name: &str, promoted: bool) -> Vec<u8> {
    traces::request(
        Service::IOS,
        "test",
        Span {
            name: name.into(),
            kind: span::SpanKind::Internal as i32,
            status: Some(Status::default()),
            trace_id: vec![1; 16],
            span_id: vec![2; 8],
            parent_span_id: vec![3; 8],
            start_time_unix_nano: TIME - 10_000_000,
            end_time_unix_nano: TIME,
            ..Default::default()
        },
        promoted,
    )
    .encode_to_vec()
}

pub fn metrics(gauge_name: &str, histogram_name: &str) -> Vec<u8> {
    let gauge = NumberDataPoint {
        time_unix_nano: TIME,
        value: Some(number_data_point::Value::AsInt(1200)),
        ..Default::default()
    };
    let distribution = HistogramDataPoint {
        time_unix_nano: TIME,
        start_time_unix_nano: TIME - 1_000_000_000,
        count: 1,
        sum: Some(10.0),
        min: Some(10.0),
        max: Some(10.0),
        explicit_bounds: vec![5.0, 10.0],
        bucket_counts: vec![0, 1, 0],
        ..Default::default()
    };
    let histogram =
        Histogram { data_points: vec![distribution], aggregation_temporality: AggregationTemporality::Delta as i32 };
    let reading = Metric {
        name: gauge_name.into(),
        unit: "ms".into(),
        data: Some(Data::Gauge(Gauge { data_points: vec![gauge] })),
        ..Default::default()
    };
    let duration = Metric {
        name: histogram_name.into(),
        unit: "ms".into(),
        data: Some(Data::Histogram(histogram)),
        ..Default::default()
    };
    metrics::request(Service::IOS, [("first", vec![reading]), ("second", vec![duration])]).encode_to_vec()
}
