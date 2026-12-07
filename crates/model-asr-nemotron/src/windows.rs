//! Where the live encoder's windows fall, and which of each window's steps are decoded. A window holds some steps of
//! 80 ms heard before, for context, then some new ones, and some after them, whose words are left for the next window
//! since it hasn't heard what follows them. The first window takes its steps after at once, and the last decodes them
//! too. Ported from `FluidAudio`'s `UnifiedStreamingWindower`.

use std::ops::Range;

use crate::{EngineError, Samples};

/// A count of the encoder's steps, or a place in a recording counted in them. What the encoder makes out of a step is
/// decoded as one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Steps(pub(crate) usize);

impl Steps {
    pub(crate) const LENGTH: Samples = Samples::from_millis(80);

    /// Where the step starts in the recording, or how long the steps are.
    pub(crate) const fn audio(self) -> Samples {
        Samples(self.0 * Self::LENGTH.0)
    }
}

/// How many of the encoder's steps of 80 ms a live window holds. A wider one gives better live text later, and a
/// narrower one makes more windows, each taking the encoder longer the more steps it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub(crate) before: Steps,
    pub(crate) new: Steps,
    pub(crate) after: Steps,
}

impl Window {
    /// What Core ML's live encoder was exported for, which it can't change: 5.6 s before, then 0.16 s new and 0.4 s
    /// after.
    pub const CORE_ML: Self = Self { before: Steps(70), new: Steps(2), after: Steps(5) };

    /// For a machine too slow for [`Self::CORE_ML`]: 5.6 s before, then 0.56 s new and 0.56 s after, so live text comes
    /// about 1.1 s after it's said rather than 0.4 s, from under a third as many windows. Its steps before and after
    /// its new ones are as many as `CORE_ML` holds in all, so a recording can change to it once a window is whole.
    #[cfg(any(not(any(target_os = "macos", target_os = "ios")), test))]
    pub(crate) const WIDER: Self = Self { before: Steps(70), new: Steps(7), after: Steps(7) };

    /// Counted in steps of 80 ms. `new` is at least one, and `before` a whole number of `new`, since a window's
    /// attention is cut into chunks of `new` from its first step, and its new steps have to be one of them.
    pub fn new(before: usize, new: usize, after: usize) -> Result<Self, EngineError> {
        if new == 0 || !before.is_multiple_of(new) {
            return Err(EngineError(format!("no window holds {before} steps before {new} new ones")));
        }
        Ok(Self { before: Steps(before), new: Steps(new), after: Steps(after) })
    }

    /// How long a whole window is.
    pub const fn audio(self) -> Samples {
        Steps(self.before.0 + self.new.0 + self.after.0).audio()
    }

    /// How far each window moves on from the one before: its new steps. The engine keeps up with what's said only if
    /// it hears a window in less time than this.
    pub const fn stride(self) -> Samples {
        self.new.audio()
    }
}

/// As the docs write it, such as `70/2/5`: its steps before, new and after.
impl std::fmt::Display for Window {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.before.0, self.new.0, self.after.0)
    }
}

#[cfg(any(test, feature = "testing"))]
impl std::str::FromStr for Window {
    type Err = EngineError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let steps: Result<Vec<usize>, _> = text.split('/').map(str::parse).collect();
        match steps.as_deref() {
            Ok(&[before, new, after]) => Self::new(before, new, after),
            _ => Err(EngineError(format!("{text} isn't a window, which is written as 70/2/5 is"))),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Windows {
    window: Window,
    taken: Samples,
    /// Every step before it has been decoded, or skipped.
    decoded: Steps,
    done: bool,
}

/// Where a window falls in the recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) start: Steps,
    pub(crate) end: Samples,
    /// Whether it's the last of the recording, whose steps after its new ones are decoded too.
    last: bool,
}

impl Windows {
    pub(crate) fn new(window: Window) -> Self {
        Self { window, taken: Samples(0), decoded: Steps(0), done: false }
    }

    pub(crate) fn window(&self) -> Window {
        self.window
    }

    /// The windows from the next on are `window`'s. Its steps before and after its new ones number at least the steps
    /// after the replaced window's new ones, which aren't decoded yet, and at most the replaced window's whole length,
    /// since the audio before that can have been let go of.
    pub(crate) fn change_to(&mut self, window: Window) {
        self.window = window;
    }

    /// `None` until enough of the recording has been `heard` for the next window.
    pub(crate) fn next(&mut self, heard: Samples) -> Option<Place> {
        let end = self.taken + self.taking().audio();
        (end <= heard && !self.done).then(|| self.take(end, false))
    }

    pub(crate) fn next_at_the_end(&mut self, heard: Samples) -> Option<Place> {
        if self.done || heard == Samples(0) {
            return None;
        }
        let end = (self.taken + self.taking().audio()).min(heard);
        Some(self.take(end, end == heard))
    }

    /// `made_out` is the place in the recording the encoder made out what it held up to. The steps follow those decoded
    /// before, and are counted as decoded.
    pub(crate) fn decode(&mut self, place: Place, made_out: Steps) -> Range<Steps> {
        let held_back = if place.last { 0 } else { self.window.after.0 };
        let to = Steps(made_out.0.saturating_sub(held_back));
        // Steps before the window can't be decoded any more, so they're skipped. A window starts its steps before
        // ahead of its new ones, so that happens only once the encoder has made out less than it held for many
        // windows running.
        let from = self.decoded.max(place.start);
        if to <= from {
            return from..from;
        }
        self.decoded = to;
        from..to
    }

    pub(crate) fn decoded_through(&self) -> Samples {
        self.decoded.audio()
    }

    /// Where the audio a window can still need starts, so what's before it can be let go of.
    pub(crate) fn needed_from(&self) -> Samples {
        Samples(self.taken.0.saturating_sub(self.window.audio().0))
    }

    /// Its new steps, and the first time the steps after them too.
    fn taking(&self) -> Steps {
        let Window { new, after, .. } = self.window;
        if self.taken == Samples(0) { Steps(new.0 + after.0) } else { new }
    }

    fn take(&mut self, end: Samples, last: bool) -> Place {
        self.taken = end;
        self.done = last;
        // On a step's start, so its steps are the recording's.
        let start = Steps(end.0.saturating_sub(self.window.audio().0).div_ceil(Steps::LENGTH.0));
        Place { start, end, last }
    }
}

impl Place {
    pub(crate) fn audio(self) -> Samples {
        self.end - self.start.audio()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::{Place, Steps, Window, Windows};
    use crate::Samples;

    /// Where the encoder's steps of `window` end: one step for each 8 of the features' 10 ms frames, rounding up, as
    /// its three convolutions that each halve the frames do.
    fn made_out(window: Place) -> Steps {
        Steps(window.start.0 + (window.audio().0 / 160).div_ceil(8))
    }

    /// Each window, with where the audio still kept started and the window it was taken with. After the window
    /// numbered `change.0`, they're `change.1`'s, if [`Windows::change_to`] lets it follow the first.
    fn decoded(
        window: Window,
        change: (usize, Window),
        buffers: &[usize],
    ) -> (Vec<usize>, Vec<(Place, Samples, Window)>) {
        let mut windows = Windows::new(window);
        let (mut heard, mut steps, mut all) = (Samples(0), Vec::new(), Vec::new());
        let around = change.1.before.0 + change.1.after.0;
        let fits = (window.after.0..=window.before.0 + window.new.0 + window.after.0).contains(&around);
        let mut run = |windows: &mut Windows, place: Place, needed_from: Samples, steps: &mut Vec<usize>| {
            let decoded = windows.decode(place, made_out(place));
            steps.extend(decoded.start.0..decoded.end.0);
            all.push((place, needed_from, windows.window()));
            if all.len() == change.0 && fits {
                windows.change_to(change.1);
            }
        };
        for buffer in buffers {
            heard = heard + Samples(*buffer);
            loop {
                let needed_from = windows.needed_from();
                let Some(window) = windows.next(heard) else { break };
                run(&mut windows, window, needed_from, &mut steps);
            }
        }
        loop {
            let needed_from = windows.needed_from();
            let Some(window) = windows.next_at_the_end(heard) else { break };
            run(&mut windows, window, needed_from, &mut steps);
        }
        (steps, all)
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn every_step_is_decoded_once_in_order_from_audio_still_kept_and_no_window_is_too_long(
            buffers in prop::collection::vec(0usize..20_000, 0..40),
            window in windows(),
            change in (0usize..60, windows()),
        ) {
            let (steps, places) = decoded(window, change, &buffers);

            let heard: usize = buffers.iter().sum();
            prop_assert_eq!(steps, (0..(heard / 160).div_ceil(8)).collect::<Vec<_>>());
            // Audio once let go of is gone, even where a wider window would have needed it.
            let mut kept_from = Samples(0);
            for (place, needed_from, window) in places {
                kept_from = kept_from.max(needed_from);
                prop_assert!(place.audio() <= window.audio(), "{:?}", place);
                prop_assert!(place.start.audio() >= kept_from, "{:?} starts before {:?}", place, kept_from);
            }
        }
    }

    fn windows() -> impl Strategy<Value = Window> {
        prop::sample::select(vec![
            Window::CORE_ML,
            Window::WIDER,
            Window::new(3, 1, 0).unwrap(),
            Window::new(12, 4, 1).unwrap(),
        ])
    }

    #[test]
    fn a_recording_changed_to_the_wider_window_once_a_window_is_whole_has_whole_windows_of_it_at_once() {
        let mut windows = Windows::new(Window::CORE_ML);
        let mut heard = Steps(7);
        let mut place = windows.next(heard.audio()).unwrap();
        while place.audio() < Window::CORE_ML.audio() {
            windows.decode(place, made_out(place));
            heard = Steps(heard.0 + 2);
            place = windows.next(heard.audio()).unwrap();
        }
        windows.decode(place, made_out(place));

        windows.change_to(Window::WIDER);
        let wider = windows.next(Steps(heard.0 + 7).audio()).unwrap();

        assert_eq!(wider.start, place.start, "it needs no audio before the last window's");
        assert_eq!(wider.audio(), Window::WIDER.audio(), "its new steps are a chunk of its attention");
        assert_eq!(windows.decode(wider, made_out(wider)), Steps(heard.0 - 5)..Steps(heard.0));
    }

    #[test]
    fn a_window_is_written_as_its_steps_before_new_and_after() {
        assert_eq!(Window::CORE_ML.to_string(), "70/2/5");
        assert_eq!("70/7/7".parse::<Window>().unwrap(), Window::new(70, 7, 7).unwrap());
        for no_window in ["70/3/5", "70/2", "70-2-5", "70/2/5/1", "seventy/2/5"] {
            assert!(no_window.parse::<Window>().is_err(), "{no_window}");
        }
    }

    #[test]
    fn a_step_is_decoded_once_the_five_after_it_have_been_heard() {
        let mut windows = Windows::new(Window::CORE_ML);

        let first = windows.next(Steps(7).audio()).unwrap();
        assert_eq!(windows.decode(first, Steps(7)), Steps(0)..Steps(2));
        assert_eq!(windows.next(Steps(8).audio()), None);
        let second = windows.next(Steps(9).audio()).unwrap();
        assert_eq!(windows.decode(second, Steps(9)), Steps(2)..Steps(4));
        assert_eq!(windows.decoded_through(), Steps(4).audio());
    }

    #[test]
    fn steps_the_windows_moved_past_before_they_were_made_out_are_skipped() {
        let mut windows = Windows::new(Window::CORE_ML);
        let mut heard = Steps(7);
        // The encoder makes out nothing of the first 40 windows, by which time they've moved past the first steps.
        for _ in 0..40 {
            let window = windows.next(heard.audio()).unwrap();
            assert!(windows.decode(window, window.start).is_empty());
            heard = Steps(heard.0 + 2);
        }

        let window = windows.next(heard.audio()).unwrap();

        assert_eq!(window.start, Steps(10), "{window:?}");
        assert_eq!(windows.decode(window, made_out(window)), Steps(10)..Steps(82), "from the window's first step");
    }

    #[test]
    fn a_recording_that_ends_where_a_window_did_has_that_window_again_for_its_last_steps() {
        let mut windows = Windows::new(Window::CORE_ML);
        let first = windows.next(Steps(7).audio()).unwrap();
        windows.decode(first, Steps(7));
        let second = windows.next(Steps(9).audio()).unwrap();
        windows.decode(second, Steps(9));

        let kept_from = windows.needed_from();
        let last = windows.next_at_the_end(Steps(9).audio()).unwrap();

        assert_eq!((last.start, last.end), (second.start, second.end), "the same audio");
        assert!(last.start.audio() >= kept_from, "the audio it needs was kept");
        assert_eq!(windows.decode(last, Steps(9)), Steps(4)..Steps(9));
        assert_eq!(windows.decoded_through(), Steps(9).audio());
        assert_eq!(windows.next_at_the_end(Steps(9).audio()), None);
    }
}
