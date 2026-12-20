use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::trace::v1::span;
use prost::Message as _;

use super::{approved_logs, approved_metrics, approved_traces, testing};

fn private() -> KeyValue {
    KeyValue::from(&opentelemetry::KeyValue::new("device", "private name"))
}

#[test]
fn the_receiver_rechecks_every_field_including_hidden_otlp_metadata() {
    let mut logs = ExportLogsServiceRequest::decode(&*testing::logs()).unwrap();
    assert!(approved_logs(&logs.encode_to_vec()));
    logs.resource_logs[0].scope_logs[0].log_records[0].body = private().value;
    assert!(!approved_logs(&logs.encode_to_vec()));
    let log = &mut logs.resource_logs[0].scope_logs[0].log_records[0];
    log.body = None;
    log.attributes.push(private());
    assert!(!approved_logs(&logs.encode_to_vec()));
    logs.resource_logs[0].scope_logs[0].log_records[0].attributes.pop();
    logs.resource_logs[0].resource.as_mut().unwrap().attributes.push(private());
    assert!(!approved_logs(&logs.encode_to_vec()));

    let mut traces = ExportTraceServiceRequest::decode(&*testing::traces()).unwrap();
    assert!(approved_traces(&traces.encode_to_vec()));
    traces.resource_spans[0].scope_spans[0].spans[0].status.as_mut().unwrap().message = "private error".into();
    assert!(!approved_traces(&traces.encode_to_vec()));
    let span = &mut traces.resource_spans[0].scope_spans[0].spans[0];
    span.status.as_mut().unwrap().message.clear();
    span.name = "dictation.model.load".into();
    span.events.push(span::Event {
        name: "app.visibility_changed".into(),
        time_unix_nano: span.start_time_unix_nano,
        attributes: vec![private()],
        ..Default::default()
    });
    assert!(!approved_traces(&traces.encode_to_vec()));

    let mut metrics = ExportMetricsServiceRequest::decode(&*testing::metrics()).unwrap();
    assert!(approved_metrics(&metrics.encode_to_vec()));
    metrics.resource_metrics[0].scope_metrics[0].metrics[0].description = "private hint".into();
    assert!(!approved_metrics(&metrics.encode_to_vec()));
    let scopes = &mut metrics.resource_metrics[0].scope_metrics;
    scopes[0].metrics[0].description.clear();
    let Some(Data::Histogram(h)) = &mut scopes[1].metrics[0].data else { panic!() };
    h.data_points[0].attributes.push(private());
    assert!(!approved_metrics(&metrics.encode_to_vec()));
}
