//! Synthetic client batches for exercising the transport and storage paths.
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::logs::v1::LogRecord;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Gauge, Histogram, HistogramDataPoint, Metric, NumberDataPoint, number_data_point,
};
use opentelemetry_proto::tonic::trace::v1::{Span, Status, span};
use prost::Message as _;

const TIME: u64 = 1_800_000_000_000_000_000;

pub fn logs() -> Vec<u8> {
    super::logs::request(LogRecord {
        event_name: "dictation.progress".into(),
        time_unix_nano: TIME,
        severity_number: 9,
        attributes: vec![KeyValue::from(&opentelemetry::KeyValue::new("audio_ms", 1200_i64))],
        trace_id: vec![1; 16],
        span_id: vec![3; 8],
        ..Default::default()
    })
    .encode_to_vec()
}

pub fn traces() -> Vec<u8> {
    super::traces::request(Span {
        name: "recognition.live".into(),
        kind: span::SpanKind::Internal as i32,
        status: Some(Status::default()),
        trace_id: vec![1; 16],
        span_id: vec![2; 8],
        parent_span_id: vec![3; 8],
        start_time_unix_nano: TIME - 10_000_000,
        end_time_unix_nano: TIME,
        ..Default::default()
    })
    .encode_to_vec()
}

pub fn metrics() -> Vec<u8> {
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
    super::metrics::request(vec![
        Metric {
            name: "dictation.audio.received".into(),
            unit: "ms".into(),
            data: Some(Data::Gauge(Gauge { data_points: vec![gauge] })),
            ..Default::default()
        },
        Metric {
            name: "dictation.inference.duration".into(),
            unit: "ms".into(),
            data: Some(Data::Histogram(histogram)),
            ..Default::default()
        },
    ])
    .encode_to_vec()
}
