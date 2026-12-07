//! Which live window this machine hears with: the narrowest, unless its first whole windows take longer than this
//! machine can keep up with, and then a wider one, whose live text comes later.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use crate::Samples;
use crate::windows::Window;

/// How many whole windows of the narrowest are timed before it's judged. It's judged by the middle one, so a step slowed
/// for a moment by something else doesn't decide.
pub(crate) const TIMED: usize = 5;

/// Kept by the engine, so once a recording finds the narrowest window too slow, the next begins with the wider one.
pub(crate) struct Pace {
    window: Cell<Window>,
    /// `None` where the encoder can't be told another window, as Core ML's can't.
    wider: Option<Window>,
    /// How long each whole window took, until there are [`TIMED`].
    took: RefCell<Vec<Duration>>,
}

impl Pace {
    /// Hears with `window`, however long its steps take.
    pub(crate) fn fixed(window: Window) -> Self {
        Self { window: Cell::new(window), wider: None, took: RefCell::new(Vec::new()) }
    }

    /// Hears with `narrow` until its first whole windows show this machine doesn't keep up with it, then with `wider`,
    /// which a recording has to be able to change to, as `Windows::change_to` says.
    #[cfg(any(not(any(target_os = "macos", target_os = "ios")), test))]
    pub(crate) fn widening(narrow: Window, wider: Window) -> Self {
        Self { wider: Some(wider), ..Self::fixed(narrow) }
    }

    /// The window a recording begins with.
    pub(crate) fn window(&self) -> Window {
        self.window.get()
    }

    /// Notes that a step of `window`, which held `held`, took `took`, and gives the wider window, for the recording to
    /// change to, once the narrowest is found too slow. Only a whole window is timed, since the encoder takes a
    /// window's audio as long as it is, so the windows before it, which hold less, take less.
    pub(crate) fn timed(&self, window: Window, held: Samples, took: Duration) -> Option<Window> {
        let wider = self.wider?;
        let mut timed = self.took.borrow_mut();
        if held < window.audio() || timed.len() == TIMED {
            return None;
        }
        timed.push(took);
        if timed.len() < TIMED {
            return None;
        }
        let mut sorted = timed.clone();
        sorted.sort_unstable();
        let middle = sorted[TIMED / 2];
        let chosen = if keeps_up(window, middle) { window } else { wider };
        let step_ms = u64::try_from(middle.as_millis()).unwrap_or(u64::MAX);
        tracing::info!(name: "dictation.live_window_chosen", window = %chosen, step_ms, "The live window was chosen");
        self.window.set(chosen);
        (chosen != window).then_some(chosen)
    }
}

/// How many times as fast as its stride plays a step has to be heard to keep up: twice, so a 70/2/5 step, which
/// brings 160 ms, has 80 ms. A step that takes longer than its audio falls further behind with each one. Twice leaves
/// the rest for a machine busier than when it was timed, and for hearing each sentence whole, which the same thread
/// does between steps.
const TIMES_AS_FAST: u32 = 2;

fn keeps_up(window: Window, took: Duration) -> bool {
    took * TIMES_AS_FAST <= window.stride().duration()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Pace, TIMED};
    use crate::Samples;
    use crate::windows::{Steps, Window};

    const WHOLE: Samples = Window::CORE_ML.audio();

    #[test]
    fn the_narrowest_window_is_kept_unless_the_middle_of_its_first_whole_steps_isnt_heard_twice_as_fast_as_said() {
        let narrow = || Pace::widening(Window::CORE_ML, Window::WIDER);
        let short = Steps(75).audio();
        let cases = [
            (
                "its middle step keeps up",
                narrow(),
                [10, 300, 80, 500, 70].map(|ms| (WHOLE, ms)).to_vec(),
                Window::CORE_ML,
            ),
            (
                "its middle step is too slow",
                narrow(),
                [90, 81, 10, 300, 20].map(|ms| (WHOLE, ms)).to_vec(),
                Window::WIDER,
            ),
            ("too few were timed", narrow(), vec![(WHOLE, 900); TIMED - 1], Window::CORE_ML),
            (
                "only whole windows are timed",
                narrow(),
                [vec![(short, 900); 30], vec![(WHOLE, 20); TIMED]].concat(),
                Window::CORE_ML,
            ),
            (
                "it's judged once",
                narrow(),
                [vec![(WHOLE, 20); TIMED], vec![(WHOLE, 900); TIMED]].concat(),
                Window::CORE_ML,
            ),
            ("Core ML's window can't change", Pace::fixed(Window::CORE_ML), vec![(WHOLE, 900); TIMED], Window::CORE_ML),
        ];

        for (case, pace, steps, chosen) in cases {
            let timed = |(held, ms)| pace.timed(pace.window(), held, Duration::from_millis(ms));
            let widened: Vec<Window> = steps.into_iter().filter_map(timed).collect();

            assert_eq!(pace.window(), chosen, "{case}");
            let expected: &[Window] = if chosen == Window::CORE_ML { &[] } else { &[Window::WIDER] };
            assert_eq!(widened, expected, "{case}: the recording is told to change once");
        }
    }
}
