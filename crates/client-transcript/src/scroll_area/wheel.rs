//! A gesture goes to what its first movement scrolls, and stays there, so a gesture that starts on the transcript
//! carries on over the blocks it meets.
//!
//! On a trackpad, a gesture runs from the fingers touching to the end of the fling they leave, which GPUI calls a plain
//! movement. A mouse wheel never touches or lifts, so a gesture is a run of its notches, which a pause ends.
//!
//! It's heard once, before anything in the transcript acts on it, since an area only hears the wheel while it's drawn.

use std::time::{Duration, Instant};

use gpui_kit::{
    Axis, DispatchPhase, ElementId, Global, IntoElement, Pixels, Point, ScrollEvent, Styled as _, TouchPhase, Window,
    canvas, point, px,
};

/// A fling arrives once a frame until it stops, so a longer silence means it's over.
const FLING_GAP: Duration = Duration::from_millis(250);
/// Long enough that a block rolling under a spinning wheel doesn't catch it, and short enough that a new spin over the
/// block doesn't seem to wait.
const SPIN_GAP: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) enum Owner {
    #[default]
    Undecided,
    Area(ElementId),
    /// The transcript, as what the gesture's first movement scrolled, or what an area at its end handed it to.
    Transcript,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Fingers {
    /// Not on a trackpad, as with a mouse wheel.
    #[default]
    Away,
    Down,
    /// Lifted, so what comes now is the fling they left.
    Lifted,
}

#[derive(Default)]
pub(super) struct Wheel {
    last_at: Option<Instant>,
    fingers: Fingers,
    moved: bool,
    axis: Option<Axis>,
    /// Along the way the gesture goes.
    pub(super) delta: Point<Pixels>,
    pub(super) flinging: bool,
    pub(super) owner: Owner,
}

impl Global for Wheel {}

impl Wheel {
    /// Takes in a wheel event before any area acts. A trackpad's movement is `precise`, and a mouse wheel's notches
    /// aren't.
    fn hear(&mut self, phase: TouchPhase, delta: Point<Pixels>, precise: bool, now: Instant) {
        let quiet = |gap| self.last_at.is_none_or(|at| now.saturating_duration_since(at) >= gap);
        let fresh = phase == TouchPhase::Started
            || match self.fingers {
                Fingers::Down => false,
                Fingers::Lifted => quiet(FLING_GAP),
                Fingers::Away => quiet(SPIN_GAP),
            };
        if fresh {
            self.fingers = if phase == TouchPhase::Started { Fingers::Down } else { Fingers::Away };
            self.owner = Owner::Undecided;
            self.moved = false;
            self.axis = None;
        } else if self.moved && self.owner == Owner::Undecided {
            // No area took the gesture's first movement, so the transcript did.
            self.owner = Owner::Transcript;
        }
        self.flinging = self.fingers == Fingers::Lifted && phase == TouchPhase::Moved;
        self.delta = self.along_the_way(delta, precise);
        self.moved |= self.delta != Point::default();
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.fingers = Fingers::Lifted;
        }
        self.last_at = Some(now);
    }

    /// A mouse wheel's notches each go one way, so they're taken as they come.
    fn along_the_way(&mut self, delta: Point<Pixels>, precise: bool) -> Point<Pixels> {
        if !precise || delta == Point::default() {
            return delta;
        }
        let first = if delta.x.abs() > delta.y.abs() { Axis::Horizontal } else { Axis::Vertical };
        match *self.axis.get_or_insert(first) {
            Axis::Vertical => point(px(0.0), delta.y),
            Axis::Horizontal => point(delta.x, px(0.0)),
        }
    }
}

/// The transcript draws it before its rows.
pub(crate) fn hears_the_wheel() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, (), window: &mut Window, _| {
            window.on_mouse_event(|event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let delta = event.delta.pixel_delta(window.line_height());
                let now = cx.background_executor().now();
                cx.default_global::<Wheel>().hear(event.touch_phase, delta, event.delta.precise(), now);
            });
        },
    )
    .absolute()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::TouchPhase::{self, Ended, Moved, Started};
    use gpui_kit::{ElementId, Pixels, Point, point, px};

    use super::{FLING_GAP, Owner, SPIN_GAP, Wheel};

    struct Heard {
        wheel: Wheel,
        now: Instant,
    }

    impl Heard {
        fn new() -> Self {
            Self { wheel: Wheel::default(), now: Instant::now() }
        }

        fn flinging(&mut self, phases: &[TouchPhase]) -> Vec<bool> {
            phases
                .iter()
                .map(|phase| {
                    self.heard(*phase, point(px(0.0), px(-10.0)), true);
                    self.wheel.flinging
                })
                .collect()
        }

        fn still(&mut self, phase: TouchPhase) {
            self.heard(phase, Point::default(), true);
        }

        fn swiped(&mut self, delta: Point<Pixels>) -> Point<Pixels> {
            self.heard(Moved, delta, true);
            self.wheel.delta
        }

        fn heard(&mut self, phase: TouchPhase, delta: Point<Pixels>, precise: bool) {
            self.now += Duration::from_millis(16);
            self.wheel.hear(phase, delta, precise, self.now);
        }
    }

    fn area() -> Owner {
        Owner::Area(ElementId::Name("output".into()))
    }

    #[test]
    fn what_comes_after_the_fingers_lift_is_a_fling() {
        let mut heard = Heard::new();

        assert_eq!(heard.flinging(&[Started, Moved, Ended, Moved, Moved]), [false, false, false, true, true]);
    }

    #[test]
    fn a_mouse_wheel_never_flings() {
        let mut heard = Heard::new();

        assert_eq!(heard.flinging(&[Moved, Moved, Moved]), [false, false, false]);
    }

    #[test]
    fn a_gesture_no_area_takes_at_first_goes_to_the_transcript() {
        let mut heard = Heard::new();
        heard.still(Started);
        heard.flinging(&[Moved]);
        assert_eq!(heard.wheel.owner, Owner::Undecided, "until its first movement has gone by");

        heard.flinging(&[Moved]);

        assert_eq!(heard.wheel.owner, Owner::Transcript);

        // Fingers that move as they touch, and lift at once, leave the fling to the transcript too.
        heard.heard(Started, point(px(0.0), px(10.0)), true);
        heard.still(Ended);
        assert_eq!(heard.wheel.owner, Owner::Transcript, "decided at the lift");
    }

    #[test]
    fn a_gesture_keeps_what_it_went_to_until_it_ends() {
        for owner in [area(), Owner::Transcript] {
            let mut heard = Heard::new();
            heard.still(Started);
            heard.wheel.owner = owner.clone();

            heard.flinging(&[Moved]);
            heard.now += SPIN_GAP;
            heard.flinging(&[Moved]);
            heard.still(Ended);
            heard.flinging(&[Moved]);

            assert_eq!(heard.wheel.owner, owner, "through a pause with the fingers down, the lift and the fling");
        }
    }

    #[test]
    fn a_gesture_goes_the_way_it_first_moved_until_it_ends() {
        let mut heard = Heard::new();
        heard.still(Started);

        assert_eq!(heard.swiped(point(px(-2.0), px(-10.0))), point(px(0.0), px(-10.0)), "down, as it mostly went");
        assert_eq!(heard.swiped(point(px(30.0), px(-4.0))), point(px(0.0), px(-4.0)), "and not sideways, however far");

        heard.still(Ended);
        assert_eq!(heard.swiped(point(px(20.0), px(-3.0))), point(px(0.0), px(-3.0)), "through the fling");

        heard.still(Started);
        assert_eq!(
            heard.swiped(point(px(-12.0), px(-5.0))),
            point(px(-12.0), px(0.0)),
            "and a new gesture can go sideways"
        );
        assert!(heard.wheel.moved, "which is moving, as going down is");
    }

    #[test]
    fn a_mouse_wheel_s_notches_go_as_they_come() {
        let mut heard = Heard::new();
        heard.heard(Moved, point(px(0.0), px(-40.0)), false);

        heard.heard(Moved, point(px(-40.0), px(0.0)), false);

        assert_eq!(heard.wheel.delta, point(px(-40.0), px(0.0)), "a notch sideways, in the same spin as one down");
    }

    #[test]
    fn touching_again_or_a_pause_starts_a_new_gesture() {
        let mut heard = Heard::new();
        heard.still(Started);
        heard.wheel.owner = area();
        heard.still(Started);
        assert_eq!(heard.wheel.owner, Owner::Undecided, "touching again");

        heard.wheel.owner = area();
        heard.still(Ended);
        heard.now += FLING_GAP;
        heard.flinging(&[Moved]);
        assert_eq!(heard.wheel.owner, Owner::Undecided, "a fling that went quiet");

        heard.wheel.owner = area();
        heard.now += SPIN_GAP;
        heard.flinging(&[Moved]);
        assert_eq!(heard.wheel.owner, Owner::Undecided, "a wheel left still");
    }
}
