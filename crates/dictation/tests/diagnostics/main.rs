#![cfg(test)]
//! This test owns the process's log, global providers and cached instruments.

mod model;

use std::time::Duration;

use dictation::fake::FakeEngine;
use dictation::{AudioIn, Dictation, Ending, Hints, Language, Update};
use opentelemetry::global;
use opentelemetry_proto::tonic::collector::logs::v1::ExportLogsServiceRequest;
use opentelemetry_proto::tonic::collector::metrics::v1::ExportMetricsServiceRequest;
use opentelemetry_proto::tonic::collector::trace::v1::ExportTraceServiceRequest;
use opentelemetry_proto::tonic::common::v1::KeyValue;
use opentelemetry_proto::tonic::common::v1::any_value::Value;
use opentelemetry_proto::tonic::logs::v1::LogRecord;
use opentelemetry_proto::tonic::metrics::v1::Metric;
use opentelemetry_proto::tonic::trace::v1::Span;
use opentelemetry_sdk::trace::{Sampler, SdkTracerProvider};
use prost::Message as _;
use telemetry_sdk::Telemetry;
use telemetry_sdk::client::{self, Exporter, Signal};

const HOME: i64 = 1;
const WORK: i64 = 2;

#[test]
fn dictation_traces_model_loads_and_recordings_and_keeps_metrics_and_logs_when_sampled_out() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = flume::unbounded();
    let exporter = Exporter::new(
        || vec![HOME, WORK],
        move |to, signal, bytes| {
            tx.send((to.to_vec(), signal, bytes)).unwrap();
        },
    );
    Telemetry::new("roundhouse-ios", Some("off")).client(exporter.clone()).start().unwrap();
    let take = || {
        exporter.flush();
        let mut batch = Batch::default();
        for (to, signal, bytes) in rx.try_iter() {
            if to.contains(&HOME) {
                batch.collect(signal, &bytes);
            } else {
                assert_eq!(to, [WORK]);
                assert_eq!(signal, Signal::Metrics);
                let mut shared = Batch::default();
                shared.collect(signal, &bytes);
                model::assert_one_wait(&shared.metrics);
            }
        }
        batch
    };
    record();
    let recording = take();
    let trace = progress_trace(&recording.logs);
    assert_tree(&recording.spans, &trace);
    assert!(recording.metrics.iter().any(|m| m.name == "dictation.audio.received"));
    model::prepare(dir.path());
    let loads = take();
    model::assert_loads(&loads.spans, &loads.logs);
    model::assert_one_wait(&loads.metrics);
    assert!(take().metrics.is_empty(), "idle metrics stop exporting");

    global::set_tracer_provider(SdkTracerProvider::builder().with_sampler(Sampler::AlwaysOff).build());
    model::prepare(dir.path());
    record();
    let unsampled = take();
    assert!(unsampled.logs.iter().any(|l| l.event_name == "dictation.model_load_retried"));
    assert_ne!(trace, progress_trace(&unsampled.logs));
    assert!(unsampled.spans.is_empty());
    assert!(unsampled.metrics.iter().any(|m| m.name == "dictation.audio.received"));
    model::assert_one_wait(&unsampled.metrics);
}

#[derive(Default)]
struct Batch {
    logs: Vec<LogRecord>,
    metrics: Vec<Metric>,
    spans: Vec<Span>,
}

impl Batch {
    fn collect(&mut self, signal: Signal, bytes: &[u8]) {
        let exported = String::from_utf8_lossy(bytes).to_lowercase();
        for private in ["quokka", "secret", "wombat", "private loader detail", "recording_id", "roundhouse.pairing"] {
            assert!(!exported.contains(private), "{exported}");
        }
        match signal {
            Signal::Logs => {
                assert!(client::approved_logs(bytes));
                let batch = ExportLogsServiceRequest::decode(bytes).unwrap();
                self.logs
                    .extend(batch.resource_logs.into_iter().flat_map(|r| r.scope_logs).flat_map(|s| s.log_records));
            }
            Signal::Metrics => {
                assert!(client::approved_metrics(bytes));
                let batch = ExportMetricsServiceRequest::decode(bytes).unwrap();
                self.metrics
                    .extend(batch.resource_metrics.into_iter().flat_map(|r| r.scope_metrics).flat_map(|s| s.metrics));
            }
            Signal::Traces => {
                assert!(client::approved_traces(bytes));
                let batch = ExportTraceServiceRequest::decode(bytes).unwrap();
                self.spans.extend(batch.resource_spans.into_iter().flat_map(|r| r.scope_spans).flat_map(|s| s.spans));
            }
        }
    }
}

fn record() {
    let engine = FakeEngine::new(&["secret", "quokka"]).hearing_nothing_whole();
    let audio = engine.saying("secret quokka");
    let worker = Dictation::start(move || Ok(Box::new(engine.clone())), Duration::from_secs(60)).unwrap();
    let hints = Hints::new(["WombatService"]);
    let (copy, copied) = flume::unbounded();
    let (recording, updates) = {
        let _owner = client::for_destination(Some(HOME));
        worker.record_with_diagnostics(AudioIn::Fed, hints, Language::Auto, Some(copy))
    };
    let _switched = client::for_destination(Some(WORK));
    let mut diagnostics = recording.diagnostics();
    recording.feed(audio.clone());
    recording.stop();
    diagnostics.stopped();
    loop {
        match updates.recv_timeout(Duration::from_secs(5)).unwrap() {
            Update::Transcript { .. } => diagnostics.received(),
            Update::Ended(Ending::Heard) => break,
            other => panic!("unexpected update {other:?}"),
        }
    }
    assert_eq!(copied.try_iter().flatten().collect::<Vec<_>>(), audio);
    diagnostics.end("heard");
}

fn progress_trace(logs: &[LogRecord]) -> Vec<u8> {
    let stopped = logs.iter().find(|e| e.event_name == "dictation.stopped").unwrap();
    let last = logs
        .iter()
        .find(|e| e.event_name == "dictation.progress" && attribute(&e.attributes, "last") == &Value::BoolValue(true))
        .unwrap();
    assert_eq!(last.trace_id.len(), 16);
    assert_eq!(stopped.trace_id, last.trace_id);
    assert_eq!(attribute(&last.attributes, "updates"), attribute(&last.attributes, "received"));
    last.trace_id.clone()
}

fn attribute<'a>(attributes: &'a [KeyValue], key: &str) -> &'a Value {
    attributes.iter().find(|a| a.key == key).unwrap().value.as_ref().unwrap().value.as_ref().unwrap()
}

fn assert_tree(spans: &[Span], trace: &[u8]) {
    assert!(spans.iter().all(|span| span.trace_id == trace), "{spans:?}");
    let named = |name| spans.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("missing {name} in {spans:?}"));
    let root = named("dictation.recording");
    for child in ["recognition.live", "recognition.finalize", "dictation.finish"] {
        assert_eq!(named(child).parent_span_id, root.span_id);
    }
}
