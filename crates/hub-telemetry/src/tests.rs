use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::metrics::v1::ResourceMetrics;
use opentelemetry_proto::tonic::metrics::v1::number_data_point::Value;
use prost::Message as _;
use protocol::model::RunId;

use super::Readings;
use super::database::{Collection, Database, Location, Target};
use super::retention::trim;
use super::testing::resource;

const DAY: i64 = 86_400_000;

impl Database {
    pub(super) fn record(&mut self, input: &Collection) -> duckdb::Result<()> {
        self.record_all(std::iter::once(input))
    }
}

fn readings(resource_metrics: Vec<ResourceMetrics>) -> Option<Readings> {
    let request = ExportMetricsServiceRequest { resource_metrics };
    Readings::from_otlp(&request.encode_to_vec())
}

pub(super) fn sample(sequence: u64, received_ms: i64, bytes: i64) -> Collection {
    Collection {
        source: "worker-a".into(),
        location: Some(Location { instance: "i".into(), project: "p".into(), workspace: "w".into() }),
        sequence,
        dropped: None,
        received_ms,
        age_ms: 0,
        points: readings(vec![resource(7, 88, 10_000_000, Some(Value::AsInt(bytes)))]).unwrap(),
    }
}

pub(super) fn target() -> Target {
    Target { worker: "worker-a".into(), instance: "i".into(), workspace: "w".into(), run: Some(RunId::new(7)) }
}

#[test]
fn recording_a_batch_again_after_reopening_keeps_one_point_and_a_late_batch_cannot_replace_the_latest() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(1, DAY, 100)).unwrap();
    store.record(&sample(3, DAY + 10, 300)).unwrap();
    drop(store);
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(3, DAY + 15, 333)).unwrap();
    store.record(&sample(2, DAY + 20, 200)).unwrap();

    let latest = store.latest(&target()).unwrap().unwrap();
    assert_eq!((latest.resident_bytes, latest.received_ms), (Some(300), DAY + 10));
    assert_eq!(latest.missed_batches, 1);
    for other in [
        Target { worker: "worker-b".into(), ..target() },
        Target { instance: "other".into(), ..target() },
        Target { workspace: "other".into(), ..target() },
        Target { run: Some(RunId::new(8)), ..target() },
    ] {
        assert_eq!(store.latest(&other).unwrap(), None);
    }
    assert_eq!(count(&store, "process_metrics"), 3);
}

#[test]
fn an_idle_workers_next_batch_follows_its_last_retained_minute_after_reopening() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Database::open(Some(dir.path())).unwrap();
    store.record(&sample(1, DAY, 100)).unwrap();
    store.record(&Collection { source: "worker-b".into(), ..sample(2, 2 * DAY + 1, 200) }).unwrap();
    assert_eq!(count(&store, "process_metric_minutes"), 1);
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
    assert_eq!(count(&store, "process_metric_minutes"), 1);
    assert_eq!(count(&store, "process_metrics"), 2);
    store.record(&sample(4, 2 * DAY + 90_001, 500)).unwrap();
    assert_eq!(count(&store, "process_metric_minutes"), 1);
    store
        .connection
        .query_row("SELECT * FROM process_metric_minutes", [], |row| {
            assert_eq!(row.get::<_, u64>("minimum")?, 100);
            assert_eq!(row.get::<_, u64>("maximum")?, 400);
            assert_eq!(row.get::<_, u64>("last_bytes")?, 400);
            assert_eq!(row.get::<_, f64>("mean_bytes")?, 250.0);
            Ok(())
        })
        .unwrap();
    store.record(&sample(5, 34 * DAY, 500)).unwrap();
    assert_eq!(count(&store, "process_metric_minutes"), 0);
    assert_eq!(count(&store, "process_metrics"), 1);
}

#[test]
fn volume_pressure_removes_oldest_receipt_minutes_first() {
    let mut store = Database::open(None).unwrap();
    store.record(&sample(1, DAY, 1)).unwrap();
    store.record(&sample(2, DAY + 60_000, 2)).unwrap();
    assert!(trim(&store.connection, 120).unwrap() <= 120);
    assert_eq!(count(&store, "process_metrics"), 1);
    assert_eq!(store.latest(&target()).unwrap().unwrap().resident_bytes, Some(2));
}

fn count(store: &Database, table: &str) -> i64 {
    store.connection.query_row(&format!("SELECT count(*) AS n FROM {table}"), [], |row| row.get("n")).unwrap()
}

#[tokio::test]
async fn a_failed_write_does_not_acknowledge_a_batch_and_a_retry_can_recover() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("telemetry");
    std::fs::write(&blocked, b"unavailable").unwrap();
    let store = super::Store::in_dir(dir.path());
    assert!(!store.record(sample(1, DAY, 123)).await);
    assert_eq!(store.latest(target()).await, None);
    std::fs::remove_file(blocked).unwrap();
    assert!(store.record(sample(1, DAY, 123)).await);
    assert_eq!(store.latest(target()).await.unwrap().resident_bytes, Some(123));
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
    assert_eq!(count(&store, "process_metrics"), 3);
    let first = store.latest(&target()).unwrap().unwrap();
    assert_eq!((first.pid, first.resident_bytes, first.age_ms), (103, Some(0), 12));
    let middle = store.latest(&Target { run: Some(RunId::new(8)), ..target() }).unwrap().unwrap();
    assert_eq!((middle.pid, middle.resident_bytes), (102, Some(999)));
    let other = Target { run: Some(RunId::new(9)), ..target() };
    let last = store.latest(&other).unwrap().unwrap();
    assert_eq!((last.pid, last.resident_bytes), (101, Some(bytes.cast_unsigned())));
    let stored: i64 = store
        .connection
        .query_row(
            "SELECT observed_ns FROM process_metrics WHERE run_id = 7 AND workspace = 'w' AND project = 'p'",
            [],
            |row| row.get("observed_ns"),
        )
        .unwrap();
    assert_eq!(stored.cast_unsigned(), ns + 2);
    store.record(&sample(2, 2 * DAY + 1, 300)).unwrap();
    assert_eq!(count(&store, "process_metric_minutes"), 3);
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

#[test]
fn upgrading_keeps_raw_agent_readings_summaries_and_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let db = duckdb::Connection::open(dir.path().join("telemetry.duckdb")).unwrap();
    db.execute_batch(
        "
        CREATE TABLE agent_memory (
            worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR,
            run_id UBIGINT, cli UINTEGER, pid UINTEGER, batch UBIGINT, observed_ns BIGINT,
            received_ms BIGINT, age_ms BIGINT, resident_bytes UBIGINT, missed UBIGINT, weight UBIGINT
        );
        CREATE TABLE agent_memory_minutes (
            worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR,
            run_id UBIGINT, cli UINTEGER, pid UINTEGER, minute_ms BIGINT, received_ms BIGINT,
            readings UBIGINT, minimum UBIGINT, maximum UBIGINT, mean_bytes DOUBLE, last_bytes UBIGINT,
            missed UBIGINT, weight UBIGINT, last_batch UBIGINT,
            PRIMARY KEY(worker, run_id, cli, minute_ms)
        );
        CREATE TABLE metric_gaps (
            worker VARCHAR, instance VARCHAR, workspace VARCHAR, project VARCHAR, batch UBIGINT,
            received_ms BIGINT, expired UBIGINT, evicted UBIGINT, rejected UBIGINT,
            dropped_bytes UBIGINT, oldest_age_ms UBIGINT, newest_age_ms UBIGINT, weight UBIGINT
        );
        INSERT INTO agent_memory_minutes VALUES ('worker-a','i','w','p',7,1,88,0,1,1,222,222,222,222,0,120,1);
        INSERT INTO agent_memory VALUES ('worker-a','i','w','p',7,1,88,2,1000000,1,0,123,0,90);",
    )
    .unwrap();
    drop(db);
    let mut store = Database::open(Some(dir.path())).unwrap();
    let point = store.latest(&target()).unwrap().unwrap();
    assert_eq!(point.resident_bytes, Some(123));
    assert_eq!(point.cpu_percent, None);
    store.record(&sample(2, DAY, 456)).unwrap();
    store.record(&sample(3, DAY + 2, 444)).unwrap();
    drop(store);

    let db = Database::open(Some(dir.path())).unwrap();
    assert_eq!(count(&db, "process_metrics"), 1);
    assert_eq!(db.latest(&target()).unwrap().unwrap().resident_bytes, Some(444));
    let count: u64 = db
        .connection
        .query_row("SELECT memory_readings FROM process_metric_minutes", [], |row| row.get("memory_readings"))
        .unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn only_the_current_hub_can_report_its_own_readings() {
    use opentelemetry_proto::tonic::common::v1::{KeyValue, any_value};
    let mut hub = resource(7, 2, 1, Some(Value::AsInt(40)));
    hub.scope_metrics[0].scope.as_mut().unwrap().name = "roundhouse.process".into();
    let attributes = &mut hub.resource.as_mut().unwrap().attributes;
    attributes.retain(|a| a.key == "process.pid");
    attributes.push(KeyValue {
        key: "roundhouse.process.role".into(),
        value: Some(opentelemetry_proto::tonic::common::v1::AnyValue {
            value: Some(any_value::Value::StringValue("hub".into())),
        }),
        ..Default::default()
    });
    let bytes = ExportMetricsServiceRequest { resource_metrics: vec![hub] }.encode_to_vec();
    assert!(Readings::from_otlp(&bytes).is_none());
    let dir = tempfile::tempdir().unwrap();
    let store = super::Store::in_dir(dir.path());
    store.record_hub(&super::testing::memory_batch(), 1);
    store.record_hub(&bytes, 2);
    // A worker receipt also covers hub readings queued before it.
    let worker = |seq| Collection { source: "worker-b".into(), ..sample(seq, 3, 123) };
    assert!(store.record(worker(1)).await);
    let latest = store.latest_hub().await.unwrap();
    assert_eq!((latest.resident_bytes, latest.missed_batches), (Some(40), 1));
    assert_eq!(store.latest(target()).await, None);
    let page = store.query(&"agent".into(), "SELECT missed FROM process_metrics".into(), vec![]).await.unwrap();
    assert_eq!(page["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(page["warnings"][0]["code"], "hub_gap");
    drop(store);
    let reopened = super::Store::in_dir(dir.path());
    reopened.record_hub(&bytes, 3);
    assert!(reopened.record(worker(2)).await);
    let current = reopened.latest_hub().await.unwrap();
    assert_eq!((current.received_ms, current.missed_batches), (3, 0));
    let db = reopened.connect().await.unwrap();
    let launches: u64 = db
        .query_row("SELECT count(distinct source) AS n FROM process_metrics WHERE role='hub'", [], |row| row.get("n"))
        .unwrap();
    assert_eq!(launches, 2);
}

#[test]
fn a_shared_flush_preserves_each_sources_gaps_and_deduplicates_redelivery() {
    let mut db = Database::open(None).unwrap();
    let other = |seq, bytes| Collection { source: "worker-b".into(), ..sample(seq, DAY + 1, bytes) };
    let inputs = [
        sample(1, DAY, 100),
        other(1, 20),
        sample(3, DAY, 300),
        sample(1, DAY, 111),
        other(2, 30),
        sample(2, DAY, 200),
    ];
    db.record_all(inputs.iter()).unwrap();
    db.record_all(inputs.iter()).unwrap();
    assert_eq!(count(&db, "process_metrics"), 5);
    let a = db.latest(&target()).unwrap().unwrap();
    let b = db.latest(&Target { worker: "worker-b".into(), ..target() }).unwrap().unwrap();
    assert_eq!((a.resident_bytes, a.missed_batches, a.received_ms), (Some(300), 1, DAY));
    assert_eq!((b.resident_bytes, b.missed_batches, b.received_ms), (Some(30), 0, DAY + 1));
    db.record_all([&sample(4, DAY + 2, 400), &other(3, 40)].into_iter()).unwrap();
    assert_eq!(db.latest(&target()).unwrap().unwrap().missed_batches, 0);
    assert_eq!(count(&db, "process_metrics"), 7);
}
