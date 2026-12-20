//! This test runs alone in its process, since a process has one log.

#![cfg(test)]

use std::io::Write;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::Value;
use telemetry::Telemetry;

#[derive(Clone, Default)]
struct Written(Arc<Mutex<Vec<u8>>>);

impl Written {
    fn events(&self) -> Vec<Value> {
        let text = String::from_utf8(self.0.lock().clone()).unwrap();
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
    }
}

impl Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_process_shares_one_service_and_keeps_local_logs_through_panics_and_export_failures() {
    let (lines, text) = (Written::default(), Written::default());
    let (to_lines, to_text) = (lines.clone(), text.clone());
    let log = Telemetry::new("test-hub", Some("loud=loudest"));
    #[cfg(feature = "local-export")]
    let dir = tempfile::tempdir().unwrap();
    #[cfg(feature = "local-export")]
    let log = log.local_export(dir.path(), |p| std::fs::File::options().create(true).append(true).open(p));
    log.json_to(move || to_lines.clone()).text_to(move || to_text.clone()).start().unwrap();

    tracing::info!(target: "hub::store", "ours");
    tracing::info!(target: "octocrab", "theirs");
    log::warn!(target: "gpui::window", "from the {} crate", "log");
    log::info!(target: "gpui::window", "theirs too");
    std::thread::Builder::new()
        .name("panicking".into())
        .spawn(|| panic!("said to nobody"))
        .unwrap()
        .join()
        .unwrap_err();

    let events = lines.events();
    let [unread, ours, logged, panicked] = events.as_slice() else { panic!("{events:?}") };
    assert!(events.iter().all(|event| event["service.name"] == "test-hub"));
    assert_eq!((&unread["event"], &unread["fields"]["given"]), (&"log.levels.unread".into(), &"loud=loudest".into()));
    assert_eq!((&ours["target"], &ours["message"]), (&"hub::store".into(), &"ours".into()));
    assert_eq!((&logged["target"], &logged["message"]), (&"gpui::window".into(), &"from the log crate".into()));
    assert_eq!(logged.get("event"), None);
    assert_eq!(logged.get("fields"), None, "nothing of where in the source it's from: {logged}");
    assert_eq!((&panicked["event"], &panicked["level"]), (&"process.panicked".into(), &"ERROR".into()));
    assert_eq!(panicked["fields"]["thread"], "panicking");
    assert!(panicked["fields"]["at"].as_str().unwrap().contains("started.rs:"), "{panicked}");
    assert_eq!(panicked["fields"]["panic"], "said to nobody");
    let text = String::from_utf8(text.0.lock().clone()).unwrap();
    assert!(text.contains("INFO hub::store: ours"), "{text}");
    assert!(Telemetry::new("test-hub", None).start().is_err(), "a process has one log");

    #[cfg(feature = "local-export")]
    check_exports(dir.path(), &lines);
}

#[cfg(feature = "local-export")]
fn check_exports(dir: &std::path::Path, lines: &Written) {
    use opentelemetry::context::FutureExt as _;
    use opentelemetry::global;
    use opentelemetry::trace::Tracer as _;

    let task = global::tracer("example").in_span("request", |parent| {
        std::thread::spawn(move || {
            let _active = parent.attach();
            global::tracer("example").in_span("thread", |_| {
                async {
                    tokio::task::yield_now().await;
                    global::tracer("example").in_span("task", |_| {
                        tracing::info!(name: "work.done", target: "hub", "Done");
                        global::meter("example").u64_counter("work.completed").build().add(1, &[]);
                    });
                }
                .with_current_context()
            })
        })
        .join()
        .unwrap()
    });
    tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
        tokio::spawn(task).await.unwrap();
        tracing::info!(name: "work.outside", target: "hub", "Outside");
    });
    telemetry::flush();

    let logged = lines.events();
    let done = logged.iter().find(|e| e["event"] == "work.done").unwrap();
    let outside = logged.iter().find(|e| e["event"] == "work.outside").unwrap();
    assert!(outside.get("trace_id").is_none());
    let path = dir.join("traces.jsonl");
    let spans = exported(&path, "resourceSpans", "scopeSpans", "spans");
    let span = |name| spans.iter().find(|s| s["name"] == name).unwrap();
    assert_eq!(span("thread")["parentSpanId"], span("request")["spanId"]);
    assert_eq!(span("task")["parentSpanId"], span("thread")["spanId"]);
    assert_eq!(done["trace_id"], span("request")["traceId"]);
    assert_eq!(done["span_id"], span("task")["spanId"]);
    let metrics = exported(&dir.join("metrics.jsonl"), "resourceMetrics", "scopeMetrics", "metrics");
    assert_eq!(metrics[0]["name"], "work.completed");

    // An unwritable destination must leave the local log usable.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(path).unwrap();
    global::tracer("example").in_span("lost", |_| {});
    telemetry::flush();
    tracing::warn!(name: "work.retried", target: "hub", "Retried");
    let after = lines.events();
    assert!(after.iter().any(|e| e["event"] == "telemetry.write_failed"));
    assert_eq!(after.last().unwrap()["event"], "work.retried");
}

#[cfg(feature = "local-export")]
fn exported(path: &std::path::Path, resources: &str, scopes: &str, records: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap();
    assert!(!text.contains("said to nobody"));
    let mut items = Vec::new();
    for line in text.lines() {
        let request: Value = serde_json::from_str(line).unwrap();
        for group in request[resources].as_array().unwrap() {
            let attributes = group["resource"]["attributes"].as_array().unwrap();
            assert!(attributes.iter().any(|a| a["key"] == "service.name" && a["value"]["stringValue"] == "test-hub"));
            for scope in group[scopes].as_array().unwrap() {
                items.extend(scope[records].as_array().unwrap().iter().cloned());
            }
        }
    }
    items
}
