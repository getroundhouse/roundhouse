#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dictation::fake::FakeEngine;
use dictation::{EngineError, Model, Readiness, RunsHere, Setup};
use serde_json::Value;

use super::exported;

// Long enough for the loader and the thread that publishes readiness to exchange messages.
const LIMIT: Duration = Duration::from_secs(5);

pub(super) fn prepare(dir: &Path) {
    let (started, attempt) = flume::unbounded();
    let (finish, result) = flume::unbounded();
    let files = models::ModelFiles { repository: "test", revision: "one", files: &[] };
    let model = Model::new(Setup {
        files,
        dir: dir.to_owned(),
        from: String::new(),
        runs_here: RunsHere::Known(Ok(())),
        load: Arc::new(move |_| {
            started.send(()).unwrap();
            result.recv_timeout(LIMIT).unwrap()?;
            Ok(Box::new(FakeEngine::new(&[])))
        }),
    });
    let fail = || Err(EngineError("private loader detail".into()));
    model.visibility_changed(true);
    model.turn_on();
    attempt.recv_timeout(LIMIT).unwrap();
    finish.send(fail()).unwrap();
    attempt.recv_timeout(LIMIT).unwrap();
    finish.send(fail()).unwrap();
    waiting::thread::until(LIMIT, "the load to fail", || matches!(model.readiness(), Readiness::Failed(_)));

    model.retry();
    attempt.recv_timeout(LIMIT).unwrap();
    model.visibility_changed(false);
    model.turn_off();
    model.visibility_changed(true);
    model.turn_on();
    finish.send(fail()).unwrap();
    attempt.recv_timeout(LIMIT).unwrap();
    finish.send(Ok(())).unwrap();
    waiting::thread::until(LIMIT, "the resumed load to succeed", || model.is_ready());

    model.turn_off();
    model.turn_on();
    attempt.recv_timeout(LIMIT).unwrap();
    model.visibility_changed(false);
    finish.send(Ok(())).unwrap();
    waiting::thread::until(LIMIT, "the model to be ready while hidden", || model.is_ready());
    telemetry::flush();
}

pub(super) fn assert_loads(lines: &str, log: &str) {
    assert!(!lines.contains("private loader detail"));
    let spans = exported(lines, "resourceSpans", "scopeSpans", "spans");
    let [failed, resumed, hidden] = spans.as_slice() else { panic!("{spans:#?}") };
    assert!(spans.iter().all(|span| span["name"] == "dictation.model.load"));
    assert_eq!(failed["status"]["code"], 2);
    assert_ne!(resumed["status"]["code"], 2);
    assert_eq!(attribute(resumed, "dictation.started_in_front")["boolValue"], true);
    assert_eq!(attribute(resumed, "dictation.retries")["intValue"], "1");
    let [left, returned, retry] = resumed["events"].as_array().unwrap().as_slice() else { panic!("{resumed}") };
    for (event, visible) in [(left, false), (returned, true)] {
        assert_eq!(event["name"], "app.visibility_changed");
        assert_eq!(attribute(event, "in_front")["boolValue"], visible);
    }
    assert_eq!(retry["name"], "dictation.model_load_retried");
    assert_eq!(attribute(hidden, "dictation.retries")["intValue"], "0");
    assert!(log.lines().any(|line| {
        let event: Value = serde_json::from_str(line).unwrap();
        event["event"] == retry["name"]
            && event["trace_id"] == resumed["traceId"]
            && event["span_id"] == resumed["spanId"]
    }));
}

fn attribute<'a>(item: &'a Value, key: &str) -> &'a Value {
    &item["attributes"].as_array().unwrap().iter().find(|a| a["key"] == key).unwrap()["value"]
}

pub(super) fn assert_one_wait(lines: &str) {
    assert!(!lines.contains("private loader detail"));
    let metrics = exported(lines, "resourceMetrics", "scopeMetrics", "metrics");
    let mut model = metrics.iter().filter(|m| m["name"].as_str().unwrap().starts_with("dictation.model."));
    let wait = model.next().unwrap();
    assert_eq!(wait["name"], "dictation.model.time_to_ready");
    assert_eq!(wait["unit"], "ms");
    let points = wait["histogram"]["dataPoints"].as_array().unwrap();
    assert_eq!(points.len(), 1);
    assert_eq!(points[0]["count"], "1");
    assert!(model.next().is_none());
}
