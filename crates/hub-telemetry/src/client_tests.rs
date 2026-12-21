use std::time::Instant;

use protocol::client::telemetry::{Batch, Receipt, Signal};
use protocol::telemetry::MAX_BATCH_BYTES;

use super::admission::{Admission, PER_SIGNAL};
use super::client::Client;
use super::database::Database;
use super::retention::{trim, trim_logs, trim_traces};
use super::testing::batch;

const DAY: i64 = 86_400_000;

fn registered(device: &str) -> Client {
    Client { device: device.into(), registered: Box::new(|| true) }
}

fn count(db: &Database, from: &str) -> i64 {
    db.connection.query_row(&format!("SELECT count(*) AS n FROM {from}"), [], |r| r.get("n")).unwrap()
}

#[test]
fn a_full_log_queue_leaves_room_for_the_same_devices_metrics_and_traces() {
    let mut admission = Admission::default();
    let now = Instant::now();
    let logs = batch(Signal::Logs, 1);
    let permits: Vec<_> =
        (0..PER_SIGNAL).map(|i| admission.accept(&format!("device{i}").into(), &logs, now).unwrap()).collect();
    let device = "device0".into();
    assert_eq!(admission.accept(&"another".into(), &logs, now), Err(Receipt::Retry));
    let metrics = Batch { otlp: vec![0; MAX_BATCH_BYTES].into(), ..batch(Signal::Metrics, 1) };
    drop(admission.accept(&device, &metrics, now).unwrap());
    assert_eq!(admission.accept(&device, &metrics, now), Err(Receipt::Retry));
    assert!(admission.accept(&"another".into(), &metrics, now).is_ok());
    assert!(admission.accept(&device, &batch(Signal::Traces, 1), now).is_ok());
    drop(permits);
    assert!(admission.accept(&device, &logs, now).is_ok());
}

#[test]
fn replay_after_reopening_is_idempotent_per_device_process_and_signal() {
    let dir = tempfile::tempdir().unwrap();
    let phone = registered("phone");
    let mut db = Database::open(Some(dir.path())).unwrap();
    for signal in [Signal::Logs, Signal::Metrics, Signal::Traces] {
        assert_eq!(db.client(&phone, &batch(signal, 1), DAY).unwrap(), Receipt::Committed);
    }
    drop(db);
    let mut db = Database::open(Some(dir.path())).unwrap();
    for signal in [Signal::Logs, Signal::Metrics, Signal::Traces] {
        assert_eq!(db.client(&phone, &batch(signal, 1), DAY + 1).unwrap(), Receipt::Committed);
    }
    assert_eq!(count(&db, "client_batches WHERE device='phone' AND age_ms=30 AND received_ms=86400000"), 3);
    assert_eq!(
        count(
            &db,
            "client_logs WHERE event_name='dictation.progress'
        AND list_contains(list_transform(attributes, lambda a : a.name='audio_ms' AND a.int_value=1200),true)"
        ),
        1
    );
    assert_eq!(count(&db, "client_metrics WHERE gauge=1200"), 1);
    assert_eq!(count(&db, "client_metrics WHERE readings=1 AND histogram_sum=10 AND list_sum(buckets)=1"), 1);
    assert_eq!(
        count(
            &db,
            "client_spans WHERE name='recognition.live' AND hex(trace_id)=repeat('01',16)
        AND hex(span_id)=repeat('02',8) AND hex(parent_span_id)=repeat('03',8)"
        ),
        1
    );

    let other = registered("second");
    let mut next = batch(Signal::Logs, 1);
    db.client(&other, &next, DAY + 1).unwrap();
    next.producer = uuid::Uuid::new_v4().to_string();
    db.client(&phone, &next, DAY + 1).unwrap();
    assert_eq!(count(&db, "client_logs"), 3);
}

#[test]
fn malformed_or_revoked_writes_leave_no_receipt_and_the_first_batch_can_show_a_gap() {
    let mut phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    let b = batch(Signal::Logs, 3);
    let invalid = Batch { otlp: vec![0xff].into(), ..b.clone() };
    assert_eq!(db.client(&phone, &invalid, DAY).unwrap(), Receipt::Rejected);
    assert_eq!(db.client(&phone, &b, DAY).unwrap(), Receipt::Committed);
    assert_eq!(count(&db, "client_batches WHERE first_batch=3 AND missed=2"), 1);
    phone.registered = Box::new(|| false);
    assert_eq!(db.client(&phone, &batch(Signal::Logs, 4), DAY + 1).unwrap(), Receipt::Retry);
    assert_eq!(count(&db, "client_logs"), 1);
    assert_eq!(count(&db, "client_batches"), 1);
}

#[test]
fn late_gauges_and_histograms_merge_by_source_time_and_expire_by_receipt() {
    let phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    let write = |db: &mut Database, seq, now| {
        assert_eq!(db.client(&phone, &batch(Signal::Metrics, seq), now).unwrap(), Receipt::Committed);
    };
    write(&mut db, 1, DAY);
    // The first batch arrived with the newer reading.
    db.connection
        .execute("UPDATE client_metrics SET gauge=900, observed_ns=observed_ns+1 WHERE gauge IS NOT NULL", [])
        .unwrap();
    write(&mut db, 2, DAY + 3_600_001);
    assert_eq!(count(&db, "client_metrics"), 2);
    assert_eq!(count(&db, "client_metric_summaries WHERE resolution_ms=1000"), 2);
    write(&mut db, 3, DAY * 2 + 1);
    assert_eq!(count(&db, "client_metric_summaries WHERE resolution_ms=60000"), 2);
    write(&mut db, 4, DAY * 2 + 3_600_002);
    assert_eq!(
        count(
            &db,
            "client_metric_summaries WHERE resolution_ms=60000 AND readings=2
        AND gauge_sum=2100 AND gauge_last=900 AND gauge_min=900 AND gauge_max=1200"
        ),
        1
    );
    assert_eq!(
        count(
            &db,
            "client_metric_summaries WHERE resolution_ms=60000 AND readings=2
        AND histogram_sum=20 AND list_sum(buckets)=2"
        ),
        1
    );
    write(&mut db, 5, DAY * 34);
    assert_eq!(count(&db, "client_metric_summaries"), 0);
    assert_eq!(count(&db, "client_metrics"), 2);
    assert!(trim(&db.connection, 1).unwrap() <= 1);
    assert_eq!(count(&db, "client_metrics"), 0);
}

#[test]
fn a_late_failure_keeps_the_whole_trace_and_pressure_prefers_debug_logs_and_routine_traces() {
    let phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    for signal in [Signal::Traces, Signal::Logs] {
        db.client(&phone, &batch(signal, 1), DAY).unwrap();
    }
    db.connection.execute_batch("UPDATE client_logs SET severity=9;
        INSERT INTO client_logs SELECT * REPLACE (5 AS severity, received_ms + 60000 AS received_ms) FROM client_logs;
        INSERT INTO client_spans SELECT * REPLACE (true AS promoted, received_ms + 60000 AS received_ms) FROM client_spans;
        INSERT INTO client_spans SELECT * REPLACE ('other' AS device) FROM client_spans WHERE NOT promoted").unwrap();
    let bytes = trim_logs(&db.connection, u64::MAX).unwrap();
    assert!(trim_logs(&db.connection, bytes - 1).unwrap() < bytes);
    assert_eq!(count(&db, "client_logs WHERE severity=9"), 1);
    assert_eq!(count(&db, "client_logs"), 1);
    let bytes = trim_traces(&db.connection, u64::MAX, DAY).unwrap();
    assert!(trim_traces(&db.connection, bytes - 1, DAY).unwrap() < bytes);
    assert_eq!(count(&db, "client_spans"), 2);
    assert_eq!(count(&db, "telemetry_cutoffs WHERE routine_before_ms>0 AND important_before_ms=0"), 2);
    db.client(&phone, &batch(Signal::Metrics, 1), DAY * 2 + 120_000).unwrap();
    assert_eq!(count(&db, "client_spans WHERE device='phone'"), 2);
    db.client(&phone, &batch(Signal::Metrics, 2), DAY * 9).unwrap();
    assert_eq!(count(&db, "client_spans"), 0);
    assert_eq!(count(&db, "client_logs"), 0);
}

#[test]
fn contiguous_batches_share_a_receipt_and_late_batches_can_fill_gaps_once() {
    let dir = tempfile::tempdir().unwrap();
    let phone = registered("phone");
    let mut db = Database::open(Some(dir.path())).unwrap();
    for seq in [1, 2, 3, 5, 6, 7] {
        assert_eq!(db.client(&phone, &batch(Signal::Metrics, seq), DAY).unwrap(), Receipt::Committed);
    }
    drop(db);
    let mut db = Database::open(Some(dir.path())).unwrap();
    for seq in [2, 3, 4, 4, 5, 6] {
        assert_eq!(db.client(&phone, &batch(Signal::Metrics, seq), DAY + 1).unwrap(), Receipt::Committed);
    }
    assert_eq!(count(&db, "client_batches WHERE first_batch=1 AND batch=3"), 1);
    assert_eq!(count(&db, "client_batches WHERE first_batch=5 AND batch=7 AND missed=1"), 1);
    assert_eq!(count(&db, "client_batches WHERE first_batch=4 AND batch=4 AND missed=0"), 1);
    assert_eq!(count(&db, "client_metrics"), 14);
}

#[tokio::test]
async fn a_client_can_retry_after_the_database_becomes_writable() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("telemetry");
    std::fs::write(&blocked, b"unavailable").unwrap();
    let store = super::Store::in_dir(dir.path());
    assert_eq!(store.client("phone".into(), batch(Signal::Logs, 1), DAY, || true).await, Receipt::Retry);
    std::fs::remove_file(blocked).unwrap();
    assert_eq!(store.client("phone".into(), batch(Signal::Logs, 1), DAY, || true).await, Receipt::Committed);
}

#[test]
fn a_producer_can_promote_an_unknown_span_and_its_events_keep_their_nanoseconds() {
    use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
    use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue, any_value};
    use opentelemetry_proto::tonic::trace::v1::span::Event;
    use prost::Message as _;

    let phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    let mut trace = batch(Signal::Traces, 1);
    let mut routine = ExportTraceServiceRequest::decode(trace.otlp.as_slice()).unwrap();
    let unmarked = &mut routine.resource_spans[0].scope_spans[0].spans[0];
    unmarked.name = "dictation.model.load".into();
    unmarked.end_time_unix_nano += 30_000_000_000;
    unmarked.status.as_mut().unwrap().code = 2;
    trace.otlp = routine.encode_to_vec().into();
    assert_eq!(db.client(&phone, &trace, DAY).unwrap(), Receipt::Committed);
    assert_eq!(count(&db, "client_spans WHERE NOT promoted"), 1);

    trace.sequence = 2;
    let bytes = telemetry_sdk::client::testing::traces("future.operation", true);
    let mut request = ExportTraceServiceRequest::decode(bytes.as_slice()).unwrap();
    let span = &mut request.resource_spans[0].scope_spans[0].spans[0];
    span.span_id = vec![3; 8];
    span.parent_span_id.clear();
    let at = span.start_time_unix_nano + 123;
    span.events = vec![
        Event {
            name: "app.visibility_changed".into(),
            time_unix_nano: at,
            attributes: vec![KeyValue {
                key: "in_front".into(),
                value: Some(AnyValue { value: Some(any_value::Value::BoolValue(true)) }),
                ..Default::default()
            }],
            ..Default::default()
        },
        Event { name: "future.step".into(), time_unix_nano: at + 1, ..Default::default() },
    ];
    trace.otlp = request.encode_to_vec().into();
    assert_eq!(db.client(&phone, &trace, DAY).unwrap(), Receipt::Committed);
    db.client(&phone, &batch(Signal::Metrics, 1), DAY * 3).unwrap();
    assert_eq!(count(&db, "client_spans WHERE promoted AND len(attributes)=0"), 1);
    assert_eq!(count(&db, "client_spans WHERE NOT promoted"), 1);
    assert_eq!(
        count(
            &db,
            &format!(
                "client_span_events WHERE name='app.visibility_changed' AND observed_ns={at}
        AND attributes[1].name='in_front' AND attributes[1].bool_value"
            )
        ),
        1
    );
    db.client(&phone, &batch(Signal::Metrics, 2), DAY * 9).unwrap();
    assert_eq!(count(&db, "client_span_events"), 0);
}

#[test]
fn merging_large_delta_histograms_cannot_overflow_and_block_the_writer() {
    let phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    for seq in 1..=2 {
        db.client(&phone, &batch(Signal::Metrics, seq), DAY).unwrap();
    }
    db.connection
        .execute_batch(
            "UPDATE client_metrics SET readings=18446744073709551615,
        buckets=[0,18446744073709551615,0] WHERE gauge IS NULL",
        )
        .unwrap();
    db.client(&phone, &batch(Signal::Logs, 1), DAY * 3).unwrap();
    assert_eq!(
        count(
            &db,
            "client_metric_summaries WHERE readings=36893488147419103230
        AND buckets[2]=36893488147419103230"
        ),
        1
    );
}

#[test]
fn after_a_quiet_day_a_stall_warning_survives_its_routine_trace() {
    let phone = registered("phone");
    let mut db = Database::open(None).unwrap();
    for signal in [Signal::Logs, Signal::Traces] {
        db.client(&phone, &batch(signal, 1), DAY).unwrap();
    }
    db.connection
        .execute_batch(
            "INSERT INTO client_logs SELECT * REPLACE (5 AS severity) FROM client_logs;
             INSERT INTO client_logs SELECT * REPLACE ('dictation.stalled' AS event_name, 13 AS severity, [] AS attributes)
             FROM client_logs WHERE severity=9",
        )
        .unwrap();
    assert_eq!(count(&db, "client_logs"), 3);
    assert_eq!(
        count(
            &db,
            "client_spans JOIN client_logs USING(device, producer, trace_id) WHERE event_name='dictation.stalled'"
        ),
        1
    );
    db.client(&phone, &batch(Signal::Metrics, 1), DAY * 2 + 1).unwrap();
    assert_eq!(count(&db, "client_logs WHERE severity=9"), 1);
    assert_eq!(count(&db, "client_logs WHERE event_name='dictation.stalled'"), 1);
    assert_eq!(count(&db, "client_logs"), 2);
    assert_eq!(count(&db, "client_spans"), 0);
}

#[tokio::test]
async fn a_registration_that_ends_after_dequeue_cannot_commit() {
    let store = super::Store::default();
    let logs = batch(Signal::Logs, 1);
    let registered = std::cell::Cell::new(true);

    let receipt = store.client("phone".into(), logs.clone(), DAY, move || registered.replace(false)).await;

    assert_eq!(receipt, Receipt::Retry);
    assert_eq!(store.client("phone".into(), logs, DAY, || true).await, Receipt::Committed);
}
