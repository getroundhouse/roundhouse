use std::time::Duration;

use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::common::v1::any_value;
use prost::Message as _;
use protocol::client::telemetry::{Receipt, Signal};
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::{QueryError, ReadKind};
use crate::Store;
use crate::testing::batch;

async fn read(store: &Store, sql: &str) -> Result<Value, QueryError> {
    store.query(&"agent".into(), sql.to_owned(), Vec::new()).await
}

#[tokio::test]
async fn values_keep_precision_types_and_column_order() {
    let store = Store::default();
    let sql = "WITH sample AS (SELECT ?::BIGINT AS ns, ?::BOOLEAN AS flag, ?::VARCHAR AS label)
        SELECT ns, flag, label, ?::DOUBLE AS f, ?::BIGINT AS missing, 1.50::DECIMAL(8,2) AS exact,
        30000000000000000000::HUGEINT AS huge, unhex('ab00') AS id, [1,2,NULL] AS numbers,
        {'valid':flag, 'timestamps': [ns]} AS nested FROM sample;";
    let page = store
        .query(
            &"agent".into(),
            sql.into(),
            vec![json!("1797768123456000000"), json!(false), json!("a';b"), json!(1.25), Value::Null],
        )
        .await
        .unwrap();
    assert_eq!(page["columns"][0], json!({"name":"ns","type":"BIGINT"}));
    assert_eq!(page["columns"][6]["type"], "HUGEINT");
    assert_eq!(
        page["rows"],
        json!([["1797768123456000000",false,"a';b",1.25,null,"1.50","30000000000000000000","AB00",[1,2,null],{"valid":false,"timestamps":["1797768123456000000"]}]])
    );
    assert_eq!(page["total_rows"], 1);
    assert!(page.get("next_cursor").is_none());
}

#[tokio::test]
async fn timestamps_with_offsets_retain_the_instant_in_utc() {
    let store = Store::default();
    let page = read(&store, "SELECT '2026-01-10 01:30:45.123456-07'::TIMESTAMPTZ AS start_time").await.unwrap();
    assert_eq!(page["columns"][0]["type"], "TIMESTAMPTZ");
    assert_eq!(page["rows"][0][0], "2026-01-10T08:30:45.123456+00:00");
}

#[tokio::test]
async fn worker_readings_cover_other_projects_and_report_skips_even_without_a_loss_report() {
    let store = Store::default();
    assert!(store.record(crate::tests::sample(1, 1, 100)).await);
    let mut second = crate::tests::sample(3, 2, 200);
    let location = second.location.as_mut().unwrap();
    location.project = "other".into();
    location.workspace = "other-workspace".into();
    second.source = "other-worker".into();
    assert!(store.record(second).await);
    let page = read(&store, "SELECT project, resident_bytes FROM process_metrics ORDER BY received_ms").await.unwrap();
    assert_eq!(page["rows"], json!([["p", 100], ["other", 200]]));
    assert_eq!(page["warnings"][0]["code"], "worker_gap");
}

#[tokio::test]
async fn the_catalog_example_finds_a_late_stall_and_distinguishes_false_from_unknown() {
    let store = Store::default();
    let caller = "agent".into();
    let page = store.schema(&caller, Some("client_logs"), Some("recognition")).unwrap();
    let sql = page["tables"][0]["examples"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .find(|example| example.contains("attributes.get_bool('recognition')"))
        .unwrap();
    for (sequence, recognition) in [(1, true), (2, false)] {
        let mut logs = batch(Signal::Logs, sequence);
        let mut request = ExportLogsServiceRequest::decode(logs.otlp.as_ref()).unwrap();
        let record = &mut request.resource_logs[0].scope_logs[0].log_records[0];
        record.event_name = "dictation.stalled".into();
        record.time_unix_nano = 1_797_768_123_456_000_000;
        let field = &mut record.attributes[0];
        field.key = "recognition".into();
        field.value.as_mut().unwrap().value = Some(any_value::Value::BoolValue(recognition));
        logs.otlp = request.encode_to_vec().into();
        let received = 1_797_768_480_000;
        assert_eq!(store.client("device".into(), logs, received, || true).await, Receipt::Committed);
    }
    let result = read(&store, sql).await.unwrap();
    assert_eq!(result["total_rows"], 1);
    assert_eq!(result["rows"][0][2], "1797768123456000000");
    let result = read(
        &store,
        "SELECT attributes.get_bool('recognition'), attributes.get_bool('absent'),
                attributes.get_int('recognition'), attributes.get_text('recognition'),
                attributes.get_double('recognition') FROM client_logs ORDER BY batch",
    )
    .await
    .unwrap();
    assert_eq!(result["rows"], json!([[true, null, null, null, null], [false, null, null, null, null]]));
}

#[tokio::test]
async fn one_read_only_statement_and_no_external_access() {
    let store = Store::default();
    for sql in [
        "DELETE FROM process_metrics",
        "SET threads=2",
        "LOAD json",
        "COMMIT",
        "ATTACH ':memory:' AS other",
        "SELECT 1; SELECT 2",
        "COMMIT; DELETE FROM process_metrics; SELECT 1",
        "COPY client_logs TO 'out.csv'",
        "CREATE TEMP TABLE temp_table (i INTEGER)",
    ] {
        assert_eq!(read(&store, sql).await, Err(QueryError::Disallowed), "{sql}");
    }
    assert!(matches!(read(&store, "SELECT FROM").await, Err(QueryError::InvalidSql(_))));
    assert_eq!(read(&store, "SELECT ?").await, Err(QueryError::Parameters));
    let page = read(&store, "SELECT ';' AS s, observed_ns FROM process_metrics").await.unwrap();
    assert_eq!(page["columns"][1]["name"], "observed_ns");
    assert_eq!(page["rows"], json!([]));
    assert_eq!(page["total_rows"], 0);
}

#[tokio::test]
async fn a_page_stays_with_one_snapshot_one_tool_and_one_chat() {
    let store = Store::default();
    assert_eq!(store.client("device".into(), batch(Signal::Logs, 2), 1, || true).await, Receipt::Committed);
    let first = read(&store, "SELECT range, (SELECT count(*) FROM client_logs) AS n FROM range(3000) ORDER BY range")
        .await
        .unwrap();
    assert_eq!(first["total_rows"], 3000);
    assert_eq!(first["warnings"][0]["code"], "device_gap");
    let cursor = first["next_cursor"].as_str().unwrap();
    let id = "agent".into();
    assert_eq!(store.more(&"other".into(), ReadKind::Query, cursor), Err(QueryError::Expired));
    assert_eq!(store.more(&id, ReadKind::Schema, cursor), Err(QueryError::Expired));
    assert_eq!(store.client("device".into(), batch(Signal::Logs, 3), 2, || true).await, Receipt::Committed);
    let old = first["rows"][0][1].clone();
    assert_ne!(read(&store, "SELECT count(*) FROM client_logs").await.unwrap()["rows"][0][0], old);
    let mut page = first.clone();
    let mut expected = 0;
    loop {
        assert_eq!(page["read_at"], first["read_at"]);
        assert_eq!(page["columns"], first["columns"]);
        assert!(page.to_string().len() <= TARGET_ANSWER_BYTES);
        for row in page["rows"].as_array().unwrap() {
            assert_eq!(row, &json!([expected, old]));
            expected += 1;
        }
        let Some(next) = page["next_cursor"].as_str() else { break };
        page = store.more(&id, ReadKind::Query, next).unwrap();
    }
    assert_eq!(expected, 3000);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(301)).await;
    assert_eq!(store.more(&id, ReadKind::Query, cursor), Err(QueryError::Expired));
}

#[tokio::test]
async fn eviction_keeps_recently_used_results_and_expires_the_oldest_cursor() {
    let store = Store::default();
    let caller = "agent".into();
    let page = || store.schema(&caller, Some("client_logs"), None).unwrap();
    let recent = page();
    let oldest = page();
    let more = |page: &Value| store.more(&caller, ReadKind::Schema, page["next_cursor"].as_str().unwrap());
    for _ in 2..64 {
        page();
    }
    let same = more(&recent).unwrap();
    page();
    assert_eq!(more(&oldest), Err(QueryError::Expired));
    assert_eq!(more(&recent).unwrap(), same);
}

#[tokio::test]
async fn a_failed_query_never_returns_the_first_page() {
    let store = Store::default();
    for (sql, problem) in [
        ("SELECT * FROM range(100001)", QueryError::TooLarge),
        ("SELECT repeat('a', 10000)", QueryError::RowTooLarge),
        ("SELECT repeat('x', 5000) FROM range(3400)", QueryError::TooLarge),
        ("SELECT map(['name'], ['value'])", QueryError::UnsupportedType),
    ] {
        assert_eq!(read(&store, sql).await.unwrap_err(), problem);
    }
    let page = read(&store, "SELECT count(*) FROM range(100001)").await.unwrap();
    assert_eq!(page["rows"], json!([[100_001]]));
}

#[tokio::test]
async fn the_deadline_interrupts_only_the_reader_and_releases_its_slot() {
    let store = Store::default();
    let caller = "caller".into();
    let expensive = store.query_within(
        &caller,
        "SELECT sum(i % 7) FROM range(1000000000000) t(i)".into(),
        vec![],
        Duration::from_millis(200),
    );
    let other = async {
        assert_eq!(read(&store, "SELECT 1").await, Err(QueryError::Busy));
        store.client("device".into(), batch(Signal::Logs, 1), 1, || true).await
    };
    let (query, receipt) = tokio::join!(biased; expensive, other);
    assert_eq!(query, Err(QueryError::Timeout));
    assert_eq!(receipt, Receipt::Committed);
    let slot = waiting::task::for_signal("the reader slot to be released", store.reader.acquire()).await.unwrap();
    drop(slot);
    let page = read(&store, "SELECT count(*) FROM client_logs").await.unwrap();
    assert_eq!(page["rows"], json!([[1]]));
}

#[tokio::test]
async fn reopening_for_a_query_keeps_external_files_closed_and_reports_store_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("outside.csv");
    std::fs::write(&file, b"number\n7\n").unwrap();
    let broken = Store::in_dir(&file);
    assert_eq!(read(&broken, "SELECT 1").await, Err(QueryError::Unavailable));
    let store = Store::in_dir(dir.path());
    let query = "SELECT * FROM read_csv(?)";
    let external = store.query(&"agent".into(), query.into(), vec![json!(file)]).await;
    assert_eq!(external, Err(QueryError::Disallowed));
    let settings = read(
        &store,
        "SELECT current_setting('enable_external_access'),current_setting('lock_configuration'),
        current_setting('autoinstall_known_extensions'),current_setting('autoload_known_extensions')",
    )
    .await
    .unwrap();
    assert_eq!(settings["rows"], json!([[false, true, false, false]]));
}

#[tokio::test]
async fn a_query_can_be_the_first_read_after_the_hub_restarts() {
    let dir = tempfile::tempdir().unwrap();
    {
        let mut db = crate::database::Database::open(Some(&dir.path().join("telemetry"))).unwrap();
        let client = crate::client::Client { device: "device".into(), registered: Box::new(|| true) };
        assert_eq!(db.client(&client, &batch(Signal::Logs, 1), 1_800_000_123_000).unwrap(), Receipt::Committed);
    }
    let store = Store::in_dir(dir.path());
    let page = store
        .query(
            &"agent".into(),
            "SELECT device, attributes.get_int('audio_ms'), attributes, observed_ns, received_ms FROM client_logs
         WHERE event_name = 'dictation.progress' AND observed_ns >= epoch_ns(?::TIMESTAMPTZ)
         AND observed_ns < epoch_ns(?::TIMESTAMPTZ)"
                .into(),
            vec![json!("2027-01-15T08:00:00Z"), json!("2027-01-15T08:01:00Z")],
        )
        .await
        .unwrap();
    assert_eq!(page["rows"][0][1], 1200);
    assert_eq!(page["rows"][0][2][0]["name"], "audio_ms");
    assert_eq!(page["rows"][0][2][0]["bool_value"], Value::Null);
    assert_eq!(page["rows"][0][3], "1800000000000000000");
    assert_eq!(page["rows"][0][4], 1_800_000_123_000_i64);
}

fn attribute(key: &str, value: any_value::Value) -> opentelemetry_proto::tonic::common::v1::KeyValue {
    use opentelemetry_proto::tonic::common::v1::{AnyValue, KeyValue};
    KeyValue { key: key.into(), value: Some(AnyValue { value: Some(value) }), ..Default::default() }
}

#[tokio::test]
async fn newer_events_fields_and_categories_are_queryable_even_when_the_catalog_has_no_match() {
    let store = Store::default();
    for (sequence, name) in [(1, "future.ready"), (2, "dictation.failed")] {
        let mut logs = batch(Signal::Logs, sequence);
        let mut request = ExportLogsServiceRequest::decode(logs.otlp.as_slice()).unwrap();
        let group = &mut request.resource_logs[0];
        group.resource.as_mut().unwrap().attributes =
            vec![attribute("service.name", any_value::Value::StringValue("future-client".into()))];
        let scope = &mut group.scope_logs[0];
        scope.scope.as_mut().unwrap().name = "future-client".into();
        let record = &mut scope.log_records[0];
        record.event_name = name.into();
        record.attributes = vec![
            attribute("error", any_value::Value::StringValue("new_category".into())),
            attribute("future.ratio", any_value::Value::DoubleValue(0.25)),
        ];
        logs.otlp = request.encode_to_vec().into();
        assert_eq!(store.client("device".into(), logs, 100, || true).await, Receipt::Committed);
    }
    let directory = store.schema(&"agent".into(), None, Some("future.")).unwrap();
    assert_eq!(directory["tables"], json!([]));
    let rows = read(
        &store,
        "SELECT device, event_name, attributes.get_text('error'), attributes.get_double('future.ratio')
        FROM client_logs ORDER BY batch",
    )
    .await
    .unwrap();
    assert_eq!(
        rows["rows"],
        json!([["device", "future.ready", "new_category", 0.25], ["device", "dictation.failed", "new_category", 0.25]])
    );
}

#[tokio::test]
async fn new_span_names_and_events_survive_together() {
    use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
    use opentelemetry_proto::tonic::trace::v1::span::Event;

    let store = Store::default();
    let mut traces = batch(Signal::Traces, 1);
    let mut request = ExportTraceServiceRequest::decode(traces.otlp.as_slice()).unwrap();
    let scope = &mut request.resource_spans[0].scope_spans[0];
    scope.scope.as_mut().unwrap().name = "future".into();
    let span = &mut scope.spans[0];
    span.name = "future.prepare".into();
    span.attributes = vec![attribute("attempt", any_value::Value::IntValue(3))];
    span.events.push(Event {
        name: "future.step".into(),
        time_unix_nano: span.start_time_unix_nano,
        attributes: vec![attribute("cold", any_value::Value::BoolValue(true))],
        ..Default::default()
    });
    traces.otlp = request.encode_to_vec().into();
    assert_eq!(store.client("device".into(), traces, 100, || true).await, Receipt::Committed);
    let rows = read(
        &store,
        "SELECT s.name, s.attributes.get_int('attempt'), e.name, e.attributes.get_bool('cold')
        FROM client_spans s JOIN client_span_events e USING(device, producer, trace_id, span_id)",
    )
    .await
    .unwrap();
    assert_eq!(rows["rows"], json!([["future.prepare", 3, "future.step", true]]));
}

#[tokio::test]
async fn a_new_metric_in_a_mixed_batch_keeps_its_unit_and_dimensions() {
    use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
    use opentelemetry_proto::tonic::metrics::v1::metric::Data;

    let store = Store::default();
    let mut metrics = batch(Signal::Metrics, 1);
    let mut request = ExportMetricsServiceRequest::decode(metrics.otlp.as_slice()).unwrap();
    let scope = &mut request.resource_metrics[0].scope_metrics[0];
    scope.scope.as_mut().unwrap().name = "future".into();
    let metric = &mut scope.metrics[0];
    metric.name = "future.size".into();
    metric.unit = "By".into();
    let Some(Data::Gauge(gauge)) = &mut metric.data else { panic!() };
    gauge.data_points[0].attributes = vec![attribute("stage", any_value::Value::StringValue("start".into()))];
    metrics.otlp = request.encode_to_vec().into();
    assert_eq!(store.client("device".into(), metrics, 100, || true).await, Receipt::Committed);
    let rows = read(&store, "SELECT name, unit, attributes.get_text('stage'), gauge FROM client_metrics ORDER BY name")
        .await
        .unwrap();
    assert_eq!(
        rows["rows"],
        json!([["dictation.inference.duration", "ms", null, null], ["future.size", "By", "start", 1200]])
    );
}
