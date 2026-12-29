use std::time::{Duration, Instant};

use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::base::motion::Transition;
use gpui_kit::{App, Window};

/// What opens from something, such as a menu from its button, arrives quickly, since it's opened many times a day.
pub const OPENS: Duration = Duration::from_millis(150);
/// Quicker still, since once it's done its job the eye is already on what's next.
pub const CLOSES: Duration = Duration::from_millis(100);
/// Longer than a menu, since a dialog asks something and opens far less often.
pub const DIALOG_OPENS: Duration = Duration::from_millis(200);
pub const DIALOG_CLOSES: Duration = Duration::from_millis(150);
/// Long enough to see where it went, and short enough not to wait for.
pub const PANEL: Duration = Duration::from_millis(200);
pub const FADE: Duration = Duration::from_millis(200);
/// Longer than a slide, since a scroll goes further, and rows passed more quickly can't be followed by eye.
pub const SCROLL: Duration = Duration::from_millis(300);

/// The composer and its first prompt part company, then settle in the chat together.
pub const LIFT: Duration = Duration::from_millis(320);

/// Start and end at rest. Most of the travel happens early enough to keep the destination in view.
pub fn lift(share: f32) -> f32 {
    let t = share.clamp(0.0, 1.0);
    t * t * (6.0 - t * (8.0 - 3.0 * t))
}

/// How long the pointer rests on something before what it shows arrives, such as a tooltip or a hover card, so passing
/// over it shows nothing. It's a wait rather than a motion.
pub const REST: Duration = Duration::from_millis(500);

/// How long the light of what's at work in the background takes to go round: the mark's, once its turn has ended with
/// something still running, a task's ring and a subagent's robot, so the three move together. Slower than the sweep of
/// an agent at work, so the two aren't taken for each other. It's a pace rather than a change.
pub const WORKING: Duration = Duration::from_millis(3600);

/// From the shortest.
#[cfg(any(test, feature = "testing"))]
pub const ALL: [(&str, Duration); 8] = [
    ("CLOSES", CLOSES),
    ("OPENS", OPENS),
    ("DIALOG_CLOSES", DIALOG_CLOSES),
    ("PANEL", PANEL),
    ("FADE", FADE),
    ("DIALOG_OPENS", DIALOG_OPENS),
    ("SCROLL", SCROLL),
    ("LIFT", LIFT),
];

#[cfg(any(test, feature = "testing"))]
pub fn written((name, time): (&str, Duration)) -> [String; 2] {
    [name.to_string(), format!("{}ms", time.as_millis())]
}

/// It slows as it arrives, which is the kit's curve for a transition.
pub fn fade() -> Transition {
    Transition::new(FADE)
}

/// A scroll to a place that can move meanwhile, such as a chat's latest row. It says what share of the way is still to
/// go rather than where to be, so whatever scrolls moves by all but that share of what's left, and gets wherever the
/// place has moved to.
#[derive(Debug)]
pub struct Scrolling {
    pub(super) since: Instant,
    pub(super) left: f32,
}

impl Scrolling {
    /// Under Reduce Motion, it's there the first time it's moved on.
    pub fn set_off(cx: &App) -> Self {
        Self { since: cx.background_executor().now(), left: 1.0 }
    }

    pub fn since(since: Instant) -> Self {
        Self { since, left: 1.0 }
    }

    /// Says what share of what was left the time before is still to go: 1 if no time has passed, and 0 once it's there,
    /// as it is at once under Reduce Motion. Asks for the next frame while it's on its way.
    pub fn move_on(&mut self, window: &mut Window, cx: &App) -> f32 {
        let share = if cx.reduce_motion() { self.arrive() } else { self.move_on_to(cx.background_executor().now()) };
        if share > 0.0 {
            window.request_animation_frame();
        }
        share
    }

    pub(super) fn move_on_to(&mut self, now: Instant) -> f32 {
        if self.left <= 0.0 {
            return 0.0;
        }
        let left = 1.0 - eased(now.saturating_duration_since(self.since), SCROLL);
        let share = left / self.left;
        self.left = left;
        share
    }

    pub(super) fn arrive(&mut self) -> f32 {
        self.left = 0.0;
        0.0
    }
}

fn eased(elapsed: Duration, over: Duration) -> f32 {
    ease_out_cubic((elapsed.as_secs_f32() / over.as_secs_f32()).min(1.0))
}

/// How far along a change is once `share` of its time has passed, both from 0 to 1, for the board that draws the curve.
#[cfg(any(test, feature = "testing"))]
pub fn along(share: f32) -> f32 {
    eased(Duration::from_secs_f32(share), Duration::from_secs(1))
}

/// Whatever owns the value keeps this, rather than a view, so one drawn for the first time partway finds it where it
/// is. It reads the clock each time it's asked, so its owner asks once as a frame starts.
#[derive(Clone, Copy, Debug)]
pub struct Sliding {
    pub(super) from: f32,
    pub(super) to: f32,
    /// `None` for one that started where it is.
    pub(super) since: Option<Instant>,
}

impl Sliding {
    pub const fn at(value: f32) -> Self {
        Self { from: value, to: value, since: None }
    }

    /// Moves toward `to` from wherever it has got to, so one turned back partway doesn't jump.
    pub fn go(&mut self, to: f32, cx: &App) {
        *self = if cx.reduce_motion() {
            Self::at(to)
        } else {
            Self { from: self.value(cx), to, since: Some(cx.background_executor().now()) }
        };
    }

    /// Under Reduce Motion that's where it's going.
    pub fn value(&self, cx: &App) -> f32 {
        match self.elapsed(cx) {
            Some(elapsed) => self.after(elapsed),
            None => self.to,
        }
    }

    /// Its value, for something drawn by it, which is drawn again on the next frame for as long as it moves.
    pub fn draw(&self, window: &mut Window, cx: &App) -> f32 {
        if self.moving(cx) {
            window.request_animation_frame();
        }
        self.value(cx)
    }

    pub fn moving(&self, cx: &App) -> bool {
        self.elapsed(cx).is_some_and(|elapsed| elapsed < PANEL)
    }

    /// `None` for one that isn't moving at all.
    pub(super) fn elapsed(&self, cx: &App) -> Option<Duration> {
        let since = self.since.filter(|_| !cx.reduce_motion())?;
        Some(cx.background_executor().now().saturating_duration_since(since))
    }

    pub(super) fn after(&self, elapsed: Duration) -> f32 {
        self.from + (self.to - self.from) * eased(elapsed, PANEL)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use gpui_kit::TestAppContext;

    use super::{PANEL, SCROLL, Scrolling, Sliding};

    fn sliding(from: f32, to: f32) -> Sliding {
        Sliding { from, to, since: None }
    }

    #[test]
    fn a_slide_starts_where_it_was_and_ends_exactly_where_its_going() {
        let shut = sliding(1.0, 0.0);

        assert!((shut.after(PANEL.mul_f32(0.0)) - 1.0).abs() < f32::EPSILON);
        assert!(shut.after(PANEL).abs() < f32::EPSILON);
        assert!(shut.after(PANEL * 3).abs() < f32::EPSILON, "and stays there");
    }

    #[test]
    fn a_slide_only_ever_moves_toward_where_its_going_and_slows_as_it_arrives() {
        let open = sliding(0.25, 1.0);
        let at: Vec<f32> = (0..=10_u8).map(|tenth| open.after(PANEL.mul_f32(f32::from(tenth) / 10.0))).collect();

        assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{at:?}");
        assert!(at[1] - at[0] > at[10] - at[9], "the first tenth covers more than the last: {at:?}");
    }

    #[gpui_kit::test]
    fn a_slide_turned_back_partway_sets_off_from_where_it_had_got_to_and_takes_its_whole_time_back(
        cx: &mut TestAppContext,
    ) {
        let mut open = Sliding::at(0.0);
        cx.update(|cx| open.go(1.0, cx));
        cx.executor().advance_clock(PANEL / 2);
        let partway = cx.update(|cx| open.value(cx));

        cx.update(|cx| open.go(0.0, cx));

        assert!(partway > 0.5 && partway < 1.0, "halfway through its time it's most of the way open: {partway}");
        let turned = cx.update(|cx| open.value(cx));
        assert!((turned - partway).abs() < f32::EPSILON, "turned back at {partway}, it doesn't jump, to {turned}");
        cx.executor().advance_clock(PANEL / 2);
        let back = cx.update(|cx| (open.moving(cx), open.value(cx)));
        assert!(back.0 && back.1 > 0.0 && back.1 < partway, "it's on its way back, not there: {back:?}");
        cx.executor().advance_clock(PANEL / 2);
        let shut = cx.update(|cx| (open.moving(cx), open.value(cx)));
        assert!(!shut.0 && shut.1.abs() < f32::EPSILON, "it's shut once its whole time is up: {shut:?}");
    }

    #[test]
    fn a_scroll_has_less_of_what_was_left_to_go_each_time_slowing_as_it_arrives_and_none_once_its_time_is_up() {
        let from = Instant::now();
        let mut scrolling = Scrolling::since(from);

        assert!((scrolling.move_on_to(from) - 1.0).abs() < f32::EPSILON, "nothing has gone as it sets off");
        let shares: Vec<f32> =
            (1..=9_u8).map(|tenth| scrolling.move_on_to(from + SCROLL / 10 * u32::from(tenth))).collect();
        let left: Vec<f32> = shares
            .iter()
            .scan(1.0, |left, share| {
                *left *= share;
                Some(*left)
            })
            .collect();
        assert!(shares.iter().all(|share| *share > 0.0 && *share < 1.0), "{shares:?}");
        assert!(1.0 - left[0] > left[7] - left[8], "the first tenth covers more than the ninth: {left:?}");
        assert!((left[4] - 0.125).abs() < 0.001, "an eighth of the way is left halfway through: {left:?}");

        assert!(scrolling.move_on_to(from + SCROLL).abs() < f32::EPSILON, "it's there once its time is up");
        assert!(scrolling.move_on_to(from + SCROLL * 3).abs() < f32::EPSILON, "and stays there");
    }
}
