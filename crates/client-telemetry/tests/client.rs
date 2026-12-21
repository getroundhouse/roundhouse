//! This test owns the global providers and log subscriber.
#![cfg(test)]

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use client_telemetry::Delivery;
use opentelemetry::context::FutureExt as _;
use opentelemetry::trace::{Span as _, Status, TraceContextExt as _, Tracer as _};
use opentelemetry::{KeyValue, global};
use opentelemetry_proto::tonic::common::v1::KeyValue as Field;
use opentelemetry_proto::tonic::metrics::v1::metric::Data;
use opentelemetry_proto::tonic::metrics::v1::number_data_point;
use protocol::client::telemetry::Signal;
use telemetry_sdk::Telemetry;
use telemetry_sdk::client::{Service, decode};

type Batch = (Vec<String>, Signal, Vec<u8>);

#[test]
fn client_exports_only_safe_fields_to_the_original_hubs_and_keeps_an_independent_log() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.log");
    let delivery = Delivery::new(Service::DESKTOP, vec!["first".into(), "second".into()]);
    Telemetry::client(delivery.exporter(), Some("info"))
        .json_to(Arc::new(std::fs::File::create(&file).unwrap()))
        .start()
        .unwrap();

    delivery.start(dir.path().into());
    let mut after = 0;
    let mut take = || {
        delivery.flush();
        queued(dir.path(), &mut after)
    };

    tracing::info!(name: "app.started", "The app started");
    tracing::error!(name: "telemetry.queue_failed", "Telemetry storage stopped");
    tracing::info!(name: "dictation.progress", audio_ms = 42, "Dictation progress");
    tracing::error!(name: "process.panicked", panic = "private message", "Panicked");
    {
        let _first = delivery.for_hub(&"first".into());
        tracing::warn!(name: "app.connection_failed", incompatible = true, "Couldn't connect to the hub");
        tracing::info!(name: "app.connected", "The hub connection is ready");
        let recording_id = uuid::Uuid::new_v4();
        tracing::info!(name: "dictation.started", recording_id = %recording_id, place = "composer", "A recording started");
        across_threads();
        tracing::warn!(name: "dictation.failed", error = "private engine message", "A recording failed");
        tracing::warn!(name: "dictation.failed", error = "engine", "A recording failed");
    }
    let log = std::fs::read_to_string(&file).unwrap();
    for name in ["app.started", "app.connection_failed", "app.connected", "telemetry.queue_failed", "private message"] {
        assert!(log.contains(name), "{log}");
    }
    assert!(log.contains("roundhouse-desktop"), "{log}");
    assert!(!log.contains("dictation."), "{log}");
    tracing::warn!(name: "dictation.microphone_denied", place = "composer", "The microphone isn't allowed");
    assert!(std::fs::read_to_string(file).unwrap().contains("dictation.microphone_denied"));
    check_recording(take());
    slow_spans(&delivery, &mut take);

    {
        let _owner = delivery.for_hub(&"first".into());
        global::tracer("other").start("dictation.recording").end();
        global::tracer("dictation").start("private.operation").end();
        global::meter("other").u64_gauge("dictation.audio.received").with_unit("ms").build().record(2, &[]);
        global::meter("dictation").u64_gauge("private.count").build().record(3, &[]);
    }
    assert!(take().is_empty(), "the producer filters undeclared instruments and scopes");
    metrics(&delivery, &mut take);
    forget(&delivery);
    assert!(take().is_empty());
}

#[expect(clippy::disallowed_methods, reason = "Read the named columns of each saved batch and its destinations")]
fn queued(dir: &std::path::Path, after: &mut i64) -> Vec<Batch> {
    let db = rusqlite::Connection::open(dir.join("delivery-v1.sqlite")).unwrap();
    let mut query = db
        .prepare(
            "SELECT id, batches.signal, otlp, group_concat(hub ORDER BY hub) AS hubs
         FROM batches JOIN pending USING(id) WHERE id > ? GROUP BY id ORDER BY id",
        )
        .unwrap();
    let mut rows = query.query([*after]).unwrap();
    let mut result = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        *after = row.get("id").unwrap();
        let hubs: String = row.get("hubs").unwrap();
        let signal = match row.get::<_, String>("signal").unwrap().as_str() {
            "logs" => Signal::Logs,
            "metrics" => Signal::Metrics,
            "traces" => Signal::Traces,
            other => panic!("unexpected signal {other}"),
        };
        result.push((hubs.split(',').map(String::from).collect(), signal, row.get("otlp").unwrap()));
    }
    result
}

fn across_threads() {
    let task = global::tracer("dictation").in_span("dictation.recording", |parent| {
        std::thread::spawn(move || {
            let _active = parent.attach();
            global::tracer("dictation").in_span("recognition.live", |cx| {
                cx.span().set_status(Status::error("private message"));
                cx.span().set_attribute(KeyValue::new("private", "private hints"));
                cx.span().add_event("private text", vec![]);
                async {
                    tokio::task::yield_now().await;
                    tracing::debug!(name: "dictation.microphone_opened", device = "private microphone", channels = 2, "The microphone opened");
                }.with_current_context()
            })
        }).join().unwrap()
    });
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        tokio::spawn(task).await.unwrap();
    });
}

fn check_recording(batches: Vec<Batch>) {
    let mut logs = Vec::new();
    let mut spans = Vec::new();
    for (targets, signal, bytes) in batches {
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        assert!(String::from_utf8_lossy(&bytes).contains("roundhouse-desktop"));
        match signal {
            Signal::Logs => {
                let log = decode::log(&bytes).unwrap();
                if matches!(log.event_name.as_str(), "app.started" | "process.panicked") {
                    assert_eq!(targets, ["first", "second"]);
                    assert!(log.attributes.is_empty());
                } else {
                    assert_eq!(targets, ["first"]);
                }
                logs.push(log);
            }
            Signal::Traces => {
                assert_eq!(targets, ["first"]);
                let decoded = decode::span(&bytes).unwrap();
                assert_eq!(decoded.promoted, decoded.span.name == "recognition.live");
                spans.push(decoded.span);
            }
            Signal::Metrics => panic!("no metrics yet"),
        }
    }
    let names: Vec<_> = logs.iter().map(|l| l.event_name.as_str()).collect();
    assert_eq!(
        names,
        [
            "app.started",
            "process.panicked",
            "app.connected",
            "dictation.started",
            "dictation.microphone_opened",
            "dictation.failed",
            "dictation.failed"
        ]
    );
    assert!(logs[3].attributes.iter().any(|a| a.key == "recording_id"));
    assert_eq!(logs[4].attributes.len(), 1);
    assert_eq!(logs[4].attributes[0].key, "channels");
    assert!(logs[5].attributes.is_empty());
    assert_eq!(logs[6].attributes.as_slice(), &[Field::from(&KeyValue::new("error", "engine"))]);
    let root = spans.iter().find(|s| s.name == "dictation.recording").unwrap();
    let child = spans.iter().find(|s| s.name == "recognition.live").unwrap();
    assert_eq!(root.span_id, child.parent_span_id);
    assert_eq!(logs[4].trace_id, root.trace_id);
    assert_eq!(logs[4].span_id, child.span_id);
    assert_eq!(child.status.as_ref().unwrap().code, 2);
}

fn slow_spans(delivery: &Delivery, take: &mut impl FnMut() -> Vec<Batch>) {
    let _first = delivery.for_hub(&"first".into());
    let tracer = global::tracer("dictation");
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
    for (name, ms, expected) in [
        ("dictation.finish", 1_999, false),
        ("dictation.finish", 2_000, true),
        ("microphone.open", 2_000, true),
        ("recognition.finalize", 2_000, true),
        ("dictation.model.load", 9_999, false),
        ("dictation.model.load", 10_000, true),
        ("dictation.recording", 60_000, false),
        ("microphone.capture", 60_000, false),
        ("recognition.live", 60_000, false),
    ] {
        let mut span = tracer.span_builder(name).with_start_time(start).start(&tracer);
        span.end_with_timestamp(start + Duration::from_millis(ms));
        let batches = take();
        let [(_, Signal::Traces, bytes)] = &batches[..] else { panic!("{name}: {batches:?}") };
        let decoded = decode::span(bytes).unwrap();
        assert_eq!(decoded.promoted, expected, "{name} at {ms} ms");
        assert!(decoded.span.attributes.is_empty());
    }
}

fn metrics(delivery: &Delivery, take: &mut impl FnMut() -> Vec<Batch>) {
    let meter = global::meter("dictation");
    let gauge = meter.u64_gauge("dictation.audio.received").with_unit("ms").build();
    let ready = meter.f64_histogram("dictation.model.time_to_ready").with_unit("ms").build();
    let inference =
        global::meter("model-asr-nemotron").f64_histogram("dictation.inference.duration").with_unit("ms").build();
    gauge.record(999, &[]);
    ready.record(3.0, &[]);
    delivery.set_paired(vec!["first".into(), "second".into(), "later".into()]);
    for (hub, value, duration) in [("first", 1, 10.0), ("second", 2, 20.0), ("missing", 99, 90.0)] {
        let _owner = delivery.for_hub(&hub.into());
        let extra = [KeyValue::new("private", "private")];
        gauge.record(value, &extra);
        inference.record(duration, &extra);
    }
    let mut counts = [0, 0];
    for (to, signal, bytes) in take() {
        assert_eq!(signal, Signal::Metrics);
        assert!(String::from_utf8_lossy(&bytes).contains("roundhouse-desktop"));
        let [hub] = to.as_slice() else { panic!("{to:?}") };
        let (index, value, duration) = match hub.as_str() {
            "first" => (0, 1, 10.0),
            "second" => (1, 2, 20.0),
            _ => panic!("wrong hub {hub}"),
        };
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        for metric in decode::metrics(&bytes).unwrap() {
            counts[index] += 1;
            match (metric.name.as_str(), metric.data) {
                ("dictation.audio.received", Some(Data::Gauge(gauge))) => {
                    assert_eq!(gauge.data_points[0].value, Some(number_data_point::Value::AsInt(value)));
                }
                ("dictation.model.time_to_ready", Some(Data::Histogram(h))) => {
                    assert_eq!(h.data_points[0].sum, Some(3.0));
                }
                ("dictation.inference.duration", Some(Data::Histogram(h))) => {
                    assert_eq!(h.data_points[0].sum, Some(duration));
                }
                _ => panic!("unexpected instrument"),
            }
        }
    }
    assert_eq!(counts, [3, 3]);
}

fn forget(delivery: &Delivery) {
    {
        let _unknown = delivery.for_hub(&"missing".into());
        tracing::info!(name: "app.visibility_changed", in_front = false, "The app changed visibility");
    }
    let _first = delivery.for_hub(&"first".into());
    let mut span = global::tracer("dictation").start("microphone.capture");
    delivery.set_paired(vec!["second".into()]);
    delivery.set_paired(vec!["first".into(), "second".into()]);
    span.end();
    tracing::warn!(name: "dictation.stalled", capture = true, "Dictation has stopped advancing");
}
