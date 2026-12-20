#![cfg(test)]
//! This test owns the process's log, global providers and cached instruments.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dictation::fake::FakeEngine;
use dictation::{AudioIn, Dictation, Ending, Hints, Language, Update};
use opentelemetry::global;
use opentelemetry_sdk::trace::{Sampler, SdkTracerProvider};
use serde_json::Value;
use telemetry::Telemetry;

#[test]
fn a_recording_has_one_trace_and_keeps_its_metrics_and_logs_when_sampled_out() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    Telemetry::new("test-phone", None)
        .json_to(Arc::new(File::create(dir.join("app.log")).unwrap()))
        .local_export(dir, |p| File::options().create(true).append(true).open(p))
        .start()
        .unwrap();

    record();
    let logs = lines(dir, "app.log");
    let trace = progress_trace(&logs);
    let spans = lines(dir, "traces.jsonl");
    assert_tree(&spans, &trace);
    let metrics = lines(dir, "metrics.jsonl");
    assert!(metrics.contains("dictation.audio.received"));
    telemetry::flush();
    assert_eq!(metrics, lines(dir, "metrics.jsonl"), "idle metrics stop writing");

    global::set_tracer_provider(SdkTracerProvider::builder().with_sampler(Sampler::AlwaysOff).build());
    record();
    let both = lines(dir, "app.log");
    let unsampled = progress_trace(both.strip_prefix(&logs).unwrap());
    assert_ne!(trace, unsampled);
    assert_eq!(lines(dir, "traces.jsonl"), spans);
    let all_metrics = lines(dir, "metrics.jsonl");
    assert!(all_metrics.strip_prefix(&metrics).unwrap().contains("dictation.audio.received"));
    for id in [&trace, &unsampled] {
        assert!(!all_metrics.contains(id.as_str().unwrap()));
    }
    assert!(!all_metrics.contains("recording_id"));
    let exported = format!("{both}{spans}{all_metrics}").to_lowercase();
    for private in ["quokka", "secret", "wombat"] {
        assert!(!exported.contains(private), "{exported}");
    }
}

fn record() {
    let engine = FakeEngine::new(&["secret", "quokka"]).hearing_nothing_whole();
    let audio = engine.saying("secret quokka");
    let worker = Dictation::start(move || Ok(Box::new(engine.clone())), Duration::from_secs(60)).unwrap();
    let hints = Hints::new(["WombatService"]);
    let (recording, updates) = worker.record_with_diagnostics(AudioIn::Fed, hints, Language::Auto);
    let mut diagnostics = recording.diagnostics();
    recording.feed(audio);
    recording.stop();
    diagnostics.stopped();
    loop {
        match updates.recv_timeout(Duration::from_secs(5)).unwrap() {
            Update::Transcript { .. } => diagnostics.received(),
            Update::Ended(Ending::Heard) => break,
            other => panic!("unexpected update {other:?}"),
        }
    }
    diagnostics.end("heard");
    telemetry::flush();
}

fn progress_trace(logs: &str) -> Value {
    let events: Vec<Value> = logs.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let stopped = events.iter().find(|e| e["event"] == "dictation.stopped").unwrap();
    let last = events.iter().find(|e| e["event"] == "dictation.progress" && e["fields"]["last"] == true).unwrap();
    assert_eq!(last["trace_id"].as_str().unwrap().len(), 32);
    assert_eq!(stopped["trace_id"], last["trace_id"]);
    assert_eq!(last["fields"]["updates"], last["fields"]["received"]);
    last["trace_id"].clone()
}

fn lines(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

fn assert_tree(lines: &str, trace: &Value) {
    let mut spans = Vec::new();
    for line in lines.lines() {
        let request: Value = serde_json::from_str(line).unwrap();
        for scope in request["resourceSpans"][0]["scopeSpans"].as_array().unwrap() {
            spans.extend(scope["spans"].as_array().unwrap().iter().cloned());
        }
    }
    assert!(spans.iter().all(|span| span["traceId"] == *trace), "{lines}");
    let named = |name| spans.iter().find(|span| span["name"] == name).unwrap();
    let root = named("dictation.recording");
    for child in ["recognition.live", "recognition.finalize", "dictation.finish"] {
        assert_eq!(named(child)["parentSpanId"], root["spanId"]);
    }
}
