use std::sync::{Arc, LazyLock, Weak};
use std::time::{Duration, Instant};

use opentelemetry::metrics::Histogram;
use opentelemetry::trace::TraceContextExt as _;
use opentelemetry::{Context, KeyValue, global};

use super::{Model, Readiness};

static TIME_TO_READY: LazyLock<Histogram<f64>> =
    LazyLock::new(|| global::meter("dictation").f64_histogram("dictation.model.time_to_ready").with_unit("ms").build());

#[derive(Default)]
pub(super) struct Diagnostics {
    in_front: Option<bool>,
    waiting: Option<Instant>,
    // A thread can still be loading after the model lets it go. Only the loader keeps its span alive.
    loads: Vec<Weak<Context>>,
}

impl Model {
    /// For clients that track visibility. Report the initial state before turning dictation on, and each
    /// change before acting on it. Turning dictation off for another reason leaves visibility unchanged.
    pub fn visibility_changed(&self, in_front: bool) {
        self.shared.state.lock().diagnostics.visibility_changed(in_front, Instant::now());
    }
}

impl Diagnostics {
    fn visibility_changed(&mut self, in_front: bool, now: Instant) {
        if self.in_front == Some(in_front) {
            return;
        }
        self.in_front = Some(in_front);
        self.waiting = in_front.then_some(now);
        for context in self.loads.iter().filter_map(Weak::upgrade) {
            context.span().add_event("app.visibility_changed", vec![KeyValue::new("in_front", in_front)]);
        }
    }

    pub(super) fn loading(&mut self, context: &Arc<Context>) {
        let Some(in_front) = self.in_front else { return };
        context.span().set_attribute(KeyValue::new("dictation.started_in_front", in_front));
        self.loads.retain(|load| load.strong_count() != 0);
        self.loads.push(Arc::downgrade(context));
    }

    pub(super) fn preparing(&mut self, now: Instant) {
        if self.in_front == Some(true) {
            self.waiting.get_or_insert(now);
        }
    }

    pub(super) fn cancel_wait(&mut self) {
        self.waiting = None;
    }

    pub(super) fn changed(&mut self, readiness: &Readiness, now: Instant) {
        match readiness {
            Readiness::Ready => {
                if let Some(elapsed) = self.ready(now) {
                    TIME_TO_READY.record(elapsed.as_secs_f64() * 1000.0, &[]);
                }
            }
            Readiness::Failed(_) | Readiness::DoesntRunHere(_) | Readiness::Off => self.cancel_wait(),
            Readiness::Downloading | Readiness::Preparing => {}
        }
    }

    fn ready(&mut self, now: Instant) -> Option<Duration> {
        self.waiting.take().map(|since| now.duration_since(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_wait_since_the_last_return_counts_even_when_preparation_continues() {
        let mut diagnostics = Diagnostics::default();
        let start = Instant::now();
        let back = start + Duration::from_mins(5);
        diagnostics.visibility_changed(true, start);
        diagnostics.preparing(start);
        diagnostics.visibility_changed(false, start + Duration::from_secs(4));
        diagnostics.visibility_changed(true, back);
        diagnostics.preparing(back + Duration::from_millis(7));
        diagnostics.visibility_changed(true, back + Duration::from_millis(15));

        let ready = back + Duration::from_millis(60);
        assert_eq!(diagnostics.ready(ready), Some(Duration::from_millis(60)));
        assert_eq!(diagnostics.ready(ready), None);
    }

    #[test]
    fn only_a_visible_wait_that_reaches_ready_counts() {
        let mut diagnostics = Diagnostics::default();
        let start = Instant::now();
        diagnostics.preparing(start);
        assert_eq!(diagnostics.ready(start), None);
        diagnostics.visibility_changed(true, start);
        diagnostics.visibility_changed(false, start);
        diagnostics.preparing(start);
        assert_eq!(diagnostics.ready(start), None);
        diagnostics.visibility_changed(true, start);
        diagnostics.cancel_wait();
        assert_eq!(diagnostics.ready(start), None);

        let enabled = start + Duration::from_mins(2);
        diagnostics.preparing(enabled);
        let ready = enabled + Duration::from_secs(1);
        assert_eq!(diagnostics.ready(ready), Some(Duration::from_secs(1)));
    }
}
