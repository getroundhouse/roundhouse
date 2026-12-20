use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::common::v1::{AnyValue, InstrumentationScope, KeyValue, any_value};
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value;
use opentelemetry_proto::tonic::metrics::v1::{
    AggregationTemporality, Metric, NumberDataPoint, ResourceMetrics, ScopeMetrics, Sum, metric,
};
use opentelemetry_proto::tonic::resource::v1::Resource;
use prost::Message as _;
use protocol::model::RunId;

use super::Readings;
use super::database::{Collection, Database, Target};
use super::retention::trim;

const DAY: i64 = 86_400_000;

fn resource(run: i64, pid: i64, observed_ns: u64, value: Option<Value>) -> ResourceMetrics {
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

pub(crate) fn memory_batch() -> Vec<u8> {
    ExportMetricsServiceRequest {
        resource_metrics: vec![
            resource(7, 101, 10_000_000, Some(Value::AsInt(100))),
            resource(8, 102, 10_000_000, Some(Value::AsInt(200))),
        ],
    }
    .encode_to_vec()
}

fn readings(resource_metrics: Vec<ResourceMetrics>) -> Option<Readings> {
    let request = ExportMetricsServiceRequest { resource_metrics };
    Readings::from_otlp(&request.encode_to_vec())
}

fn sample(sequence: u64, received_ms: i64, bytes: i64) -> Collection {
    Collection {
        worker: "worker-a".into(),
        instance: "i".into(),
        project: "p".into(),
        workspace: "w".into(),
        sequence,
        dropped: None,
        received_ms,
        age_ms: 0,
        points: readings(vec![resource(7, 88, 10_000_000, Some(Value::AsInt(bytes)))]).unwrap(),
    }
}

pub(super) fn target() -> Target {
    Target { worker: "worker-a".into(), instance: "i".into(), workspace: "w".into(), run: RunId::new(7) }
}

#[test]
fn reopening_after_a_lost_receipt_keeps_one_point_and_a_late_batch_cannot_replace_the_latest() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(1, DAY, 100)).unwrap();
    store.record(&sample(3, DAY + 10, 300)).unwrap();
    drop(store);
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(3, DAY + 15, 333)).unwrap();
    store.record(&sample(2, DAY + 20, 200)).unwrap();

    let latest = store.latest(&target()).unwrap().unwrap();
    assert_eq!((latest.resident_bytes, latest.received_ms), (300, DAY + 10));
    assert_eq!(latest.missed_batches, 1);
    for other in [
        Target { worker: "worker-b".into(), ..target() },
        Target { instance: "other".into(), ..target() },
        Target { workspace: "other".into(), ..target() },
        Target { run: RunId::new(8), ..target() },
    ] {
        assert_eq!(store.latest(&other).unwrap(), None);
    }
    assert_eq!(count(&store, "agent_memory"), 3);
}

#[test]
fn an_idle_workers_next_batch_follows_its_last_retained_minute_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(1, DAY, 100)).unwrap();
    store.record(&Collection { worker: "worker-b".into(), ..sample(2, 2 * DAY + 1, 200) }).unwrap();
    assert_eq!(count(&store, "agent_memory_minutes"), 1);
    assert_eq!(store.latest(&target()).unwrap(), None);
    drop(store);

    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(2, 2 * DAY + 2, 300)).unwrap();

    assert_eq!(store.latest(&target()).unwrap().unwrap().missed_batches, 0);
}

#[test]
fn late_arrivals_extend_the_same_source_minute_and_expire_by_receipt_time() {
    let mut store = Database::open(None).unwrap();
    store.record(&sample(1, DAY, 100)).unwrap();
    store.record(&sample(2, DAY + 90_000, 400)).unwrap();
    store.record(&sample(3, 2 * DAY + 1, 300)).unwrap();
    assert_eq!(count(&store, "agent_memory_minutes"), 1);
    assert_eq!(count(&store, "agent_memory"), 2);
    store.record(&sample(4, 2 * DAY + 90_001, 500)).unwrap();
    assert_eq!(count(&store, "agent_memory_minutes"), 1);
    store
        .connection
        .query_row("SELECT * FROM agent_memory_minutes", [], |row| {
            assert_eq!(row.get::<_, u64>("minimum")?, 100);
            assert_eq!(row.get::<_, u64>("maximum")?, 400);
            assert_eq!(row.get::<_, u64>("last_bytes")?, 400);
            assert_eq!(row.get::<_, f64>("mean_bytes")?, 250.0);
            Ok(())
        })
        .unwrap();
    store.record(&sample(5, 34 * DAY, 500)).unwrap();
    assert_eq!(count(&store, "agent_memory_minutes"), 0);
    assert_eq!(count(&store, "agent_memory"), 1);
}

#[test]
fn volume_pressure_removes_oldest_receipt_minutes_first() {
    let mut store = Database::open(None).unwrap();
    store.record(&sample(1, DAY, 1)).unwrap();
    store.record(&sample(2, DAY + 60_000, 2)).unwrap();
    assert!(trim(&store.connection, 120).unwrap() <= 120);
    assert_eq!(count(&store, "agent_memory"), 1);
    assert_eq!(store.latest(&target()).unwrap().unwrap().resident_bytes, 2);
}

fn count(store: &Database, table: &str) -> i64 {
    store.connection.query_row(&format!("SELECT count(*) AS n FROM {table}"), [], |row| row.get("n")).unwrap()
}

#[tokio::test]
async fn a_failed_write_does_not_acknowledge_a_batch_and_a_retry_can_recover() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("telemetry");
    std::fs::write(&blocked, b"unavailable").unwrap();
    let store = super::Metrics::in_dir(dir.path());
    assert!(!store.record(sample(1, DAY, 123)).await);
    assert_eq!(store.latest(target()).await, None);
    std::fs::remove_file(blocked).unwrap();
    assert!(store.record(sample(1, DAY, 123)).await);
    assert_eq!(store.latest(target()).await.unwrap().resident_bytes, 123);
}

#[test]
fn only_a_confirmed_gap_carries_the_producers_loss_report() {
    let mut store = Database::open(None).unwrap();
    let loss = protocol::worker::metrics::Dropped {
        expired: 1,
        evicted: 2,
        rejected: 0,
        bytes: 3_400,
        oldest_age_ms: 301_000,
        newest_age_ms: 1_000,
    };
    let report = |n| Collection { dropped: Some(loss), ..sample(n, DAY, 123) };
    store.record(&report(4)).unwrap();
    store.record(&report(4)).unwrap();
    assert_eq!(store.latest(&target()).unwrap().unwrap().dropped, Some(loss));
    store.record(&report(6)).unwrap();
    let point = store.latest(&target()).unwrap().unwrap();
    assert_eq!((point.missed_batches, point.dropped), (1, None));
    assert_eq!(count(&store, "metric_gaps"), 1);
    store.record(&sample(7, DAY * 32, 123)).unwrap();
    assert_eq!(count(&store, "metric_gaps"), 0);
}

#[test]
fn a_replayed_batch_preserves_each_runs_values_and_nanoseconds_once() {
    let mut store = Database::open(None).unwrap();
    let ns = 1_797_227_921_986_123_457;
    let bytes = 9_007_199_254_740_993;
    let points = readings(vec![
        resource(9, 101, ns, Some(Value::AsInt(bytes))),
        resource(8, 102, ns + 1, Some(Value::AsInt(999))),
        resource(7, 103, ns + 2, Some(Value::AsInt(0))),
    ])
    .unwrap();
    let input = Collection { points, age_ms: 12, ..sample(1, DAY, 1) };
    store.record(&input).unwrap();
    store.record(&input).unwrap();
    assert_eq!(count(&store, "agent_memory"), 3);
    let first = store.latest(&target()).unwrap().unwrap();
    assert_eq!((first.pid, first.resident_bytes, first.age_ms), (103, 0, 12));
    let middle = store.latest(&Target { run: RunId::new(8), ..target() }).unwrap().unwrap();
    assert_eq!((middle.pid, middle.resident_bytes), (102, 999));
    let other = Target { run: RunId::new(9), ..target() };
    let last = store.latest(&other).unwrap().unwrap();
    assert_eq!((last.pid, last.resident_bytes), (101, bytes.cast_unsigned()));
    let stored: i64 = store
        .connection
        .query_row(
            "SELECT observed_ns FROM agent_memory WHERE run_id = 7 AND workspace = 'w' AND project = 'p'",
            [],
            |row| row.get("observed_ns"),
        )
        .unwrap();
    assert_eq!(stored.cast_unsigned(), ns + 2);
    store.record(&sample(2, 2 * DAY + 1, 300)).unwrap();
    assert_eq!(count(&store, "agent_memory_minutes"), 3);
}

#[test]
fn a_missing_or_invalid_value_cannot_shift_later_measurements_to_another_run() {
    for invalid in [None, Some(Value::AsDouble(100.0)), Some(Value::AsInt(-1)), Some(Value::AsDouble(f64::NAN))] {
        assert!(readings(vec![resource(7, 1, 1, invalid), resource(9, 2, 2, Some(Value::AsInt(100)))]).is_none());
    }
    for invalid in [0, u64::MAX] {
        assert!(readings(vec![resource(7, 1, invalid, Some(Value::AsInt(100)))]).is_none());
    }
}
