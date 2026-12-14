// Changed for Roundhouse: a window can time just its own frames on demand.
// The profiler keeps recording even with tracing and its overlay turned off.

use super::{Duration, Instant, Window};
use std::collections::VecDeque;

/// One newly drawn scene, timed up to its submission to the platform.
/// This does not include GPU execution or the wait for display afterwards.
#[derive(Clone, Copy, Default)]
pub struct FrameSample {
    /// Time since the previous new scene was submitted, including any idle time.
    pub interval: Option<Duration>,
    /// Whether the previous frame had already asked for another.
    pub continuous: bool,
    /// From the first invalidation or frame callback to the start of drawing.
    /// Includes waiting for the next refresh when the window changed between ticks.
    pub main_wait: Option<Duration>,
    /// Time spent drawing the scene, including the three passes below.
    pub draw: Duration,
    /// Building elements and requesting layout.
    pub layout: Duration,
    /// Computing layout and running prepaint.
    pub prepaint: Duration,
    /// Painting the elements.
    pub paint: Duration,
    /// Time inside the platform renderer, including any wait for a drawable.
    pub submit: Duration,
    /// From the first input that invalidated the window to submission.
    pub input: Option<Duration>,
    /// Whether scrolling invalidated the window for this frame.
    pub scrolled: bool,
    /// Number of window invalidations since the previous draw began.
    pub invalidations: usize,
}

pub(super) struct FrameHistory {
    samples: VecDeque<FrameSample>,
    limit: Duration,
    span: Duration,
    last_submit: Option<Instant>,
    updates: usize,
    input: Option<Instant>,
    scrolled: bool,
    pub(super) requested_at: Option<Instant>,
    drawing: Option<Instant>,
    pass: Instant,
    current: FrameSample,
}

impl Window {
    /// Keeps new frames for this long. Zero stops measurement and frees the history.
    /// Measuring never requests a frame.
    pub fn set_frame_history(&mut self, limit: Duration) {
        if !cfg!(feature = "profiler") {
            let mut inner = self.invalidator.inner.borrow_mut();
            inner.time_frames = !limit.is_zero();
            inner.frame_dirty = Default::default();
        }
        self.frame_history = (!limit.is_zero()).then(|| {
            Box::new(FrameHistory {
                samples: VecDeque::new(),
                span: Duration::ZERO,
                limit,
                last_submit: None,
                updates: self.invalidator.update_count(),
                input: None,
                scrolled: false,
                requested_at: None,
                drawing: None,
                pass: Instant::now(),
                current: FrameSample::default(),
            })
        });
    }

    /// Time since the most recent sample, so a quiet window stays aligned with other measurements.
    pub fn last_frame_age(&self) -> Option<Duration> {
        Some(Instant::now().saturating_duration_since(self.frame_history.as_ref()?.last_submit?))
    }

    /// Samples in submission order, or None when measurement is off.
    pub fn frame_history(&self) -> Option<&VecDeque<FrameSample>> {
        self.frame_history.as_ref().map(|history| &history.samples)
    }
}

impl FrameHistory {
    pub(super) fn input(&mut self, start: Instant, scrolled: bool) {
        self.input.get_or_insert(start);
        self.scrolled |= scrolled;
    }

    pub(super) fn begin(&mut self, updates: usize, dirty_at: Option<Instant>) {
        let now = Instant::now();
        self.drawing = Some(now);
        let first = self.requested_at.take().into_iter().chain(dirty_at).min();
        self.current.main_wait = first.map(|t| now.saturating_duration_since(t));
        self.current.invalidations = updates.wrapping_sub(self.updates);
        self.updates = updates;
    }

    pub(super) fn layout(&mut self) {
        self.pass = Instant::now();
    }

    pub(super) fn prepaint(&mut self) {
        let now = Instant::now();
        self.current.layout = now.duration_since(self.pass);
        self.pass = now;
    }

    pub(super) fn paint(&mut self) {
        let now = Instant::now();
        self.current.prepaint = now.duration_since(self.pass);
        self.pass = now;
    }

    pub(super) fn painted(&mut self) {
        self.current.paint = Instant::now().duration_since(self.pass);
    }

    pub(super) fn drawn(&mut self) {
        if let Some(start) = self.drawing {
            self.current.draw = Instant::now().duration_since(start);
        }
    }

    pub(super) fn submitted(&mut self, start: Instant, requested_next: bool) {
        // The platform can present the same scene again without a new draw.
        if self.drawing.take().is_none() {
            return;
        }
        let now = Instant::now();
        let mut frame = std::mem::take(&mut self.current);
        frame.interval = self.last_submit.replace(now).map(|last| now.duration_since(last));
        frame.submit = now.duration_since(start);
        frame.input = self.input.take().map(|input| now.duration_since(input));
        frame.scrolled = std::mem::take(&mut self.scrolled);
        self.current.continuous = requested_next;
        // The first sample's interval starts outside the retained span.
        self.span += frame.interval.unwrap_or_default();
        self.samples.push_back(frame);
        while self.span >= self.limit {
            self.samples.pop_front();
            self.span -= self.samples[0].interval.unwrap_or_default();
        }
    }
}
