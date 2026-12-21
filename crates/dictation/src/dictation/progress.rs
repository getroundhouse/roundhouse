//! One recording. A snapshot can see adjacent instants at different stages, so differences saturate.
//! No stage waits for the observer, even when the observer is writing a log.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

use opentelemetry::trace::{Span as _, TraceContextExt as _, Tracer as _};
use opentelemetry::{Context, KeyValue, global};

use crate::{Language, Samples};

pub(super) struct Progress {
    pub(super) context: Context,
    started: Instant,
    counts: Counts,
}

#[derive(Default)]
struct Counts {
    opened: AtomicBool,
    closed: AtomicBool,
    audio: Step,
    first_audio_ms: AtomicU64,
    peak: AtomicU64,
    gap_ms: AtomicU64,
    processed: Step,
    decoded: AtomicU64,
    slowest_live_ms: AtomicU64,
    updates: Step,
    previews: AtomicU64,
    finalizing: AtomicU64,
    finalized: Step,
    empty: AtomicU64,
    final_ms: AtomicU64,
    received: Step,
    applied: Step,
    inserted: AtomicU64,
}

#[derive(Default)]
struct Step {
    total: AtomicU64,
    last_ms: AtomicU64,
}

impl Step {
    fn add(&self, amount: u64, now: u64) -> u64 {
        self.total.fetch_add(amount, Relaxed);
        self.last_ms.swap(now, Relaxed)
    }

    fn count(&self) -> u64 {
        self.total.load(Relaxed)
    }

    fn age(&self, now: u64) -> Option<u64> {
        (self.count() != 0).then(|| now.saturating_sub(self.last_ms.load(Relaxed)))
    }
}

impl Progress {
    pub(super) fn start(language: Language) -> Arc<Self> {
        // Each recording starts a trace, keeping the caller's other context (including its hub).
        let root = Context::current();
        let mut span = global::tracer("dictation").start_with_context("dictation.recording", &root);
        span.set_attribute(KeyValue::new("dictation.language", language.code()));
        Arc::new(Self { context: root.with_span(span), started: Instant::now(), counts: Counts::default() })
    }

    fn now(&self) -> u64 {
        milliseconds(self.started.elapsed())
    }

    pub(super) fn opened(&self) {
        self.counts.opened.store(true, Relaxed);
    }

    pub(super) fn closed(&self) {
        self.counts.closed.store(true, Relaxed);
    }

    /// Called by the microphone. Reuse the meter's windows. Only timestamp and count here.
    pub(super) fn audio(&self, samples: usize, peak: u8) {
        let now = self.now();
        let first = self.counts.audio.count() == 0;
        let last = self.counts.audio.add(samples as u64, now);
        if first {
            self.counts.first_audio_ms.store(now, Relaxed);
        } else {
            let gap = now.saturating_sub(last).saturating_sub(audio_ms(samples as u64));
            self.counts.gap_ms.fetch_max(gap, Relaxed);
        }
        self.counts.peak.fetch_max(u64::from(peak), Relaxed);
    }

    pub(super) fn processed(&self, samples: usize, through: Samples, took: Duration) {
        self.counts.processed.add(samples as u64, self.now());
        self.counts.decoded.store(through.0 as u64, Relaxed);
        self.counts.slowest_live_ms.fetch_max(milliseconds(took), Relaxed);
    }

    pub(super) fn published(&self, preview: bool) {
        self.counts.updates.add(1, self.now());
        if preview {
            self.counts.previews.fetch_add(1, Relaxed);
        }
    }

    pub(super) fn finalizing(&self) {
        self.counts.finalizing.fetch_add(1, Relaxed);
    }

    pub(super) fn finalized(&self, took: Duration, empty: bool) {
        self.counts.final_ms.fetch_add(milliseconds(took), Relaxed);
        self.counts.finalized.add(1, self.now());
        if empty {
            self.counts.empty.fetch_add(1, Relaxed);
        }
    }

    pub(super) fn received(&self) {
        self.counts.received.add(1, self.now());
    }

    pub(super) fn applied(&self) {
        self.counts.applied.add(1, self.now());
    }

    pub(super) fn inserted(&self) {
        self.counts.inserted.fetch_add(1, Relaxed);
    }

    pub(super) fn snapshot(&self, previous: Option<&mut Waiting>) {
        let _active = self.context.clone().attach();
        let c = &self.counts;
        let now = self.now();
        let audio = audio_ms(c.audio.count());
        let processed = audio_ms(c.processed.count());
        let backlog = audio.saturating_sub(processed);
        let peak = c.peak.swap(0, Relaxed);
        let updates = c.updates.count();
        let received = c.received.count();
        let update_age = c.updates.age(now);
        super::metrics::observe(audio, processed, backlog, peak, update_age.unwrap_or(now));
        tracing::info!(
            name: "dictation.progress",
            elapsed_ms = now,
            last = previous.is_none(),
            microphone_opened = c.opened.load(Relaxed),
            input_closed = c.closed.load(Relaxed),
            first_audio_ms = (c.audio.count() != 0).then(|| c.first_audio_ms.load(Relaxed)),
            audio_ms = audio,
            audio_age_ms = c.audio.age(now),
            gap_ms = c.gap_ms.swap(0, Relaxed),
            peak_percent = peak,
            processed_ms = processed,
            processed_age_ms = c.processed.age(now),
            decoded_through_ms = audio_ms(c.decoded.load(Relaxed)),
            backlog_ms = backlog,
            slowest_live_ms = c.slowest_live_ms.swap(0, Relaxed),
            updates,
            previews = c.previews.load(Relaxed),
            update_age_ms = update_age,
            finalizations = c.finalizing.load(Relaxed),
            finalized = c.finalized.count(),
            final_age_ms = c.finalized.age(now),
            empty_results = c.empty.load(Relaxed),
            final_ms = c.final_ms.load(Relaxed),
            received,
            received_age_ms = c.received.age(now),
            applied = c.applied.count(),
            applied_age_ms = c.applied.age(now),
            inserted = c.inserted.load(Relaxed),
            "Dictation progress"
        );
        if let Some(previous) = previous {
            previous.check(c);
        }
    }
}

/// Warn only if work was already pending one snapshot ago and the stage hasn't moved since.
/// The first word after a long silence can be waiting a few milliseconds for the field.
#[derive(Default)]
pub(super) struct Waiting {
    capture: Option<u64>,
    recognition: Option<u64>,
    finalizer: Option<u64>,
    field: Option<u64>,
}

impl Waiting {
    fn check(&mut self, c: &Counts) {
        let open = c.opened.load(Relaxed) && !c.closed.load(Relaxed);
        let pending = c.finalizing.load(Relaxed) > c.finalized.count();
        let capture = stalled(&mut self.capture, open, &c.audio);
        let recognition = stalled(&mut self.recognition, c.audio.count() > c.processed.count(), &c.processed);
        let finalizer = stalled(&mut self.finalizer, pending, &c.finalized);
        let field = stalled(&mut self.field, c.updates.count() > c.received.count(), &c.received);
        if capture || recognition || finalizer || field {
            tracing::warn!(
                name: "dictation.stalled",
                capture, recognition, finalizer, field,
                "Dictation has stopped advancing"
            );
        }
    }
}

fn stalled(previous: &mut Option<u64>, waiting: bool, step: &Step) -> bool {
    let now = waiting.then(|| step.count());
    let before = std::mem::replace(previous, now);
    now.is_some() && now == before
}

/// Short enough to see a stall well before the 30 s backlog limit.
pub(super) const INTERVAL: Duration = Duration::from_secs(2);

fn milliseconds(took: Duration) -> u64 {
    u64::try_from(took.as_millis()).unwrap_or(u64::MAX)
}

fn audio_ms(samples: u64) -> u64 {
    samples / Samples::from_millis(1).0 as u64
}

#[cfg(test)]
mod tests {
    use telemetry_sdk::testing::Logs;

    use super::*;
    use crate::dictation::buffer::Buffer;
    use crate::dictation::recording::Input;

    #[test]
    fn a_snapshot_with_every_age_set_has_exactly_the_declared_progress_fields() {
        let logs = Logs::capture();
        let progress = Progress::start(Language::Auto);
        progress.audio(Samples::SECOND.0, 25);
        progress.processed(Samples::SECOND.0, Samples::SECOND, Duration::ZERO);
        progress.published(false);
        progress.finalized(Duration::ZERO, false);
        progress.received();
        progress.applied();
        progress.snapshot(None);

        let snapshot = logs.events().pop().unwrap();
        let event = client_signals::SIGNALS.event(snapshot["event"].as_str().unwrap()).unwrap();
        let fields = snapshot["fields"].as_object().unwrap();
        for attribute in &event.attributes {
            assert!(fields.contains_key(&attribute.name), "missing {}", attribute.name);
        }
        assert_eq!(fields.len(), event.attributes.len(), "{fields:?}");
    }

    #[test]
    fn snapshots_distinguish_silence_a_stuck_model_a_late_field_and_a_lost_microphone() {
        let logs = Logs::capture();
        let p = Progress::start(Language::Auto);
        assert!(!p.context.span().is_recording(), "the test has no trace provider");
        let mut mic = Buffer::new(None);
        mic.progress = Some(p.clone());
        p.opened();
        let mut previous = Waiting::default();
        let mut tick = || p.snapshot(Some(&mut previous));
        let second = Samples::SECOND;
        mic.audio(vec![0.0; second.0]);
        p.processed(second.0, second, Duration::ZERO);
        tick();
        let silent = &logs.events()[0]["fields"];
        assert_eq!(silent["audio_ms"], 1000);
        assert_eq!(silent["peak_percent"], 0);
        assert_eq!(silent["backlog_ms"], 0);

        mic.audio(vec![0.5; second.0]);
        tick();
        mic.audio(vec![0.5; second.0]);
        tick();
        let events = logs.events();
        assert_eq!(events[2]["fields"]["backlog_ms"], 2000);
        assert!(events[2]["fields"]["peak_percent"].as_u64().unwrap() > 0);
        assert_eq!(events[3]["event"], "dictation.stalled");
        assert_eq!(events[3]["fields"]["recognition"], true);
        assert_eq!(events[3]["fields"]["capture"], false);

        p.processed(2 * second.0, Samples::from_secs(3), Duration::ZERO);
        p.published(true);
        tick();
        mic.audio(vec![0.0; second.0]);
        tick();
        let events = logs.events();
        let stalled = events.last().unwrap();
        assert_eq!(stalled["fields"]["field"], true);
        assert_eq!(stalled["fields"]["recognition"], false);
        p.received();
        p.applied();
        p.processed(second.0, Samples::from_secs(4), Duration::ZERO);
        tick();
        assert_eq!(logs.events().last().unwrap()["fields"]["capture"], true);
        mic.end(Input::Lost(sound::MicrophoneError::Interrupted));
        tick();
        assert_eq!(logs.events().last().unwrap()["event"], "dictation.progress");

        p.finalizing();
        tick();
        tick();
        assert_eq!(logs.events().last().unwrap()["fields"]["finalizer"], true);
        p.finalized(Duration::from_millis(100), true);
        p.snapshot(None);
        let last = logs.events().pop().unwrap();
        assert_eq!(last["fields"]["empty_results"], 1);
        assert_eq!(last["fields"]["final_ms"], 100);
    }
}
