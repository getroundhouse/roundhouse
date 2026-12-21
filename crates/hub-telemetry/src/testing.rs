use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::{AnyValue, InstrumentationScope, KeyValue, any_value};
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Metric, NumberDataPoint, ResourceMetrics, ScopeMetrics, Sum, metric,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use prost::Message as _;
use protocol::client::telemetry::{Batch, Signal};
use telemetry_sdk::client::testing;

pub(super) fn resource(run: i64, pid: i64, observed_ns: u64, value: Option<Value>) -> ResourceMetrics {
    let attribute = |name: &str, value| KeyValue {
        key: name.into(),
        value: Some(AnyValue { value: Some(value) }),
        ..Default::default()
    };
    let attributes = vec![
        attribute("roundhouse.run.id", any_value::Value::IntValue(run)),
        attribute("roundhouse.cli.number", any_value::Value::IntValue(1)),
        attribute("process.pid", any_value::Value::IntValue(pid)),
        attribute("session_id", any_value::Value::StringValue("untrusted".into())),
    ];
    let point = NumberDataPoint { time_unix_nano: observed_ns, value, ..Default::default() };
    let sum = Sum {
        data_points: vec![point],
        aggregation_temporality: AggregationTemporality::Cumulative.into(),
        is_monotonic: false,
    };
    let metric = Metric {
        name: "process.memory.usage".into(),
        unit: "By".into(),
        data: Some(metric::Data::Sum(sum)),
        ..Default::default()
    };
    let scope = InstrumentationScope { name: "roundhouse.agent".into(), ..Default::default() };
    let scope = ScopeMetrics { scope: Some(scope), metrics: vec![metric], ..Default::default() };
    ResourceMetrics {
        resource: Some(Resource { attributes, ..Default::default() }),
        scope_metrics: vec![scope],
        ..Default::default()
    }
}

pub fn memory_batch() -> Vec<u8> {
    ExportMetricsServiceRequest {
        resource_metrics: vec![
            resource(7, 101, 10_000_000, Some(Value::AsInt(100))),
            resource(8, 102, 10_000_000, Some(Value::AsInt(200))),
        ],
    }
    .encode_to_vec()
}

pub fn batch(signal: Signal, sequence: u64) -> Batch {
    let otlp = match signal {
        Signal::Logs => testing::logs("dictation.progress", "audio_ms"),
        Signal::Traces => testing::traces("recognition.live", false),
        Signal::Metrics => testing::metrics("dictation.audio.received", "dictation.inference.duration"),
    };
    Batch { producer: "a8d19d24-e13d-4c42-8d7b-5d458f59e9b1".into(), sequence, signal, age_ms: 30, otlp: otlp.into() }
}
