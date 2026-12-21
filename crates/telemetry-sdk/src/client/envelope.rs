use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point;
use prost::Message as _;

use super::{decode, testing};

#[test]
fn logs_require_a_single_record_with_unique_scalar_fields_and_valid_times() {
    let bytes = testing::logs("test.progress", "elapsed_ms");
    let rejected = |edit: fn(&mut ExportLogsServiceRequest)| {
        let mut request = ExportLogsServiceRequest::decode(&*bytes).unwrap();
        edit(&mut request);
        assert!(decode::log(&request.encode_to_vec()).is_none());
    };
    assert!(decode::log(&bytes).is_some());
    rejected(|r| r.resource_logs.push(r.resource_logs[0].clone()));
    rejected(|r| r.resource_logs[0].resource = None);
    rejected(|r| r.resource_logs[0].scope_logs[0].scope = None);
    rejected(|r| {
        let log = &mut r.resource_logs[0].scope_logs[0].log_records[0];
        log.body = log.attributes[0].value.clone();
    });
    rejected(|r| r.resource_logs[0].scope_logs[0].log_records[0].time_unix_nano = u64::MAX);
    rejected(|r| r.resource_logs[0].scope_logs[0].log_records[0].trace_id.clear());
    rejected(|r| {
        let fields = &mut r.resource_logs[0].scope_logs[0].log_records[0].attributes;
        fields.push(fields[0].clone());
    });
    rejected(|r| {
        let field = &mut r.resource_logs[0].scope_logs[0].log_records[0].attributes[0];
        field.value.as_mut().unwrap().value = Some(Value::BytesValue(vec![1]));
    });
}

#[test]
fn spans_require_valid_ids_times_and_a_status_without_a_message() {
    let bytes = testing::traces("test.operation", false);
    assert!(decode::span(&bytes).is_some());
    let mut request = ExportTraceServiceRequest::decode(&*bytes).unwrap();
    let span = &mut request.resource_spans[0].scope_spans[0].spans[0];
    span.status.as_mut().unwrap().message = "raw error".into();
    assert!(decode::span(&request.encode_to_vec()).is_none());

    let mut request = ExportTraceServiceRequest::decode(&*bytes).unwrap();
    let span = &mut request.resource_spans[0].scope_spans[0].spans[0];
    span.end_time_unix_nano = span.start_time_unix_nano - 1;
    assert!(decode::span(&request.encode_to_vec()).is_none());

    let mut request = ExportTraceServiceRequest::decode(&*bytes).unwrap();
    request.resource_spans[0].scope_spans[0].spans[0].span_id.pop();
    assert!(decode::span(&request.encode_to_vec()).is_none());
}

#[test]
fn a_promotion_is_a_boolean_and_stays_out_of_queryable_attributes() {
    let bytes = testing::traces("test.operation", true);
    let decoded = decode::span(&bytes).unwrap();
    assert!(decoded.promoted);
    assert!(decoded.span.attributes.is_empty());
    assert!(!decode::span(&testing::traces("test.operation", false)).unwrap().promoted);

    let mut request = ExportTraceServiceRequest::decode(&*bytes).unwrap();
    let span = &mut request.resource_spans[0].scope_spans[0].spans[0];
    span.attributes[0].value.as_mut().unwrap().value = Some(Value::StringValue("true".into()));
    assert!(decode::span(&request.encode_to_vec()).is_none());
}

#[test]
fn invalid_gauges_and_histograms_reject_the_entire_batch() {
    let bytes = testing::metrics("test.size", "test.duration");
    assert_eq!(decode::metrics(&bytes).unwrap().len(), 2);
    let mut request = ExportMetricsServiceRequest::decode(&*bytes).unwrap();
    let Some(Data::Gauge(gauge)) = &mut request.resource_metrics[0].scope_metrics[0].metrics[0].data else { panic!() };
    gauge.data_points[0].value = Some(number_data_point::Value::AsInt(-1));
    assert!(decode::metrics(&request.encode_to_vec()).is_none());

    let mut request = ExportMetricsServiceRequest::decode(&*bytes).unwrap();
    let Some(Data::Histogram(histogram)) = &mut request.resource_metrics[0].scope_metrics[1].metrics[0].data else {
        panic!()
    };
    histogram.data_points[0].bucket_counts[0] += 1;
    assert!(decode::metrics(&request.encode_to_vec()).is_none());
}
