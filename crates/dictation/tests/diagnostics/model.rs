#![cfg(test)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dictation::fake::FakeEngine;
use dictation::{EngineError, Model, Readiness, RunsHere, Setup};
use opentelemetry_proto::tonic::metrics::v1::metric::Data;

use super::{LogRecord, Metric, Span, Value, attribute};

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
}

pub(super) fn assert_loads(spans: &[Span], log: &[LogRecord]) {
    let [failed, resumed, hidden] = spans else { panic!("{spans:#?}") };
    assert!(spans.iter().all(|span| span.name == "dictation.model.load"));
    assert_eq!(failed.status.as_ref().unwrap().code, 2);
    assert_ne!(resumed.status.as_ref().unwrap().code, 2);
    assert_eq!(attribute(&resumed.attributes, "dictation.started_in_front"), &Value::BoolValue(true));
    assert_eq!(attribute(&resumed.attributes, "dictation.retries"), &Value::IntValue(1));
    let [left, returned, retry] = resumed.events.as_slice() else { panic!("{resumed:?}") };
    for (event, visible) in [(left, false), (returned, true)] {
        assert_eq!(event.name, "app.visibility_changed");
        assert_eq!(attribute(&event.attributes, "in_front"), &Value::BoolValue(visible));
    }
    assert_eq!(retry.name, "dictation.model_load_retried");
    assert_eq!(attribute(&hidden.attributes, "dictation.retries"), &Value::IntValue(0));
    assert!(log.iter().any(|event| {
        event.event_name == retry.name && event.trace_id == resumed.trace_id && event.span_id == resumed.span_id
    }));
}

pub(super) fn assert_one_wait(metrics: &[Metric]) {
    let mut model = metrics.iter().filter(|m| m.name.starts_with("dictation.model."));
    let wait = model.next().unwrap();
    assert_eq!(wait.name, "dictation.model.time_to_ready");
    assert_eq!(wait.unit, "ms");
    let Some(Data::Histogram(histogram)) = &wait.data else { panic!("{wait:?}") };
    assert_eq!(histogram.data_points.len(), 1);
    assert_eq!(histogram.data_points[0].count, 1);
    assert!(model.next().is_none());
}
