//! The status mark: a half circle of dots around a turntable, like a roundhouse seen from above. It has three
//! layers, each about one thing. The fan's colour is the work, where the workspace's pull request stands, and nothing
//! else changes it. A chat's fan is grey, since the pull request is the workspace's. A white light over it is the
//! agent: sweeping the fan while it works, and kept to the inner row once its turn has ended with something still
//! running. And the turntable is about you: red when the agent stopped short. A chat waiting on you, or with a reply
//! you haven't read, isn't on the mark, since the name beside it says to look.

use gpui_kit::{App, Bounds, Hsla, IntoElement, Pixels, Styled, Window, black, canvas, px, size};

use crate::IconSize;
use crate::traits::Reach;

/// The two sizes a mark comes in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    /// In the sidebar.
    Row,
    /// Beside text: chat tabs, Home's rows and the working line. It's as big as a large icon at each reach, as the
    /// owner decided, since a large icon stands in the place a mark has, so a call's icon and the working line's mark
    /// take one place, and the words after them line up.
    Inline,
}

impl Size {
    /// How wide a mark of this size is drawn, for lining things up with it.
    pub fn width(self) -> Pixels {
        self.width_at(Reach::now())
    }

    /// The same at `reach`.
    pub const fn width_at(self, reach: Reach) -> Pixels {
        match self {
            Size::Row => px(26.),
            Size::Inline => IconSize::Large.size_at(reach),
        }
    }
}

use crate::clock;
use crate::colors::colors;
use crate::fan::{self, ASPECT, Dot, Fan, as_f32};
use crate::small_fan::{self, SmallFan};
use crate::work::Work;

/// What the agent is doing, and whether it needs you.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Signal {
    /// Not running. Nothing moves.
    Idle,
    /// Being set up. The fan fills in, in white.
    SettingUp,
    /// Working. A white light sweeps the fan, the outer rows trailing.
    Working,
    /// Its turn has ended with something still running that isn't the agent's own work, such as a command or a
    /// monitor. The light keeps to the inner row, beside the turntable, which is lit, and goes slower: something is
    /// alive there, and it isn't the agent.
    Background,
    /// Stopped short. The turntable turns red.
    Failed,
}

/// The moment, in seconds, a mark that isn't moving is drawn at. It catches a working mark with its light on the fan.
pub(crate) const STILL_S: f64 = 0.9;
const SWEEP_S: f64 = 2.4;
/// How long the light of something in the background takes to cross the inner row, or to go round a task's ring.
/// Slower than a working agent's sweep, so the two aren't taken for each other.
pub(crate) const BACKGROUND_S: f64 = 3.6;
const BUILD_S: f64 = 4.8;
/// How far along the fan the outer row of a working mark trails the inner row, whatever its rows.
pub(crate) const TRAIL: f32 = 0.18;
/// How strongly the agent's light shows over the fan's colour, where it's brightest.
pub(crate) const LIGHT: f32 = 0.92;

/// A workspace's mark, whose fan is in its pull request's colour.
pub fn mark(signal: Signal, work: Work, size: Size, cx: &App) -> impl IntoElement {
    sized(drawn(Painted::now(signal, work, cx)), size.width())
}

/// A chat's mark, which says only what its agent is doing. A pull request is the workspace's, not one chat's, so the
/// fan is grey, and the workspace's mark shows the pull request.
pub fn chat_mark(signal: Signal, size: Size, cx: &App) -> impl IntoElement {
    mark(signal, Work::NoPr, size, cx)
}

/// The sidebar's mark in one ink, black, with nothing on it and holding still: the item in a Mac's menu bar shows it
/// as a template image, which the menu bar colours as it does its own icons, by how much of each pixel it covers. Its
/// turntable is as strong as its dots, since one ink has no quieter shade.
pub fn template_mark() -> impl IntoElement {
    let ink = black();
    let mark = Painted { signal: Signal::Idle, color: ink, hub: ink, t: STILL_S, moves: false };
    let size = template_mark_size();
    drawn(mark).flex_none().w(size.width).h(size.height)
}

/// How big [`template_mark`] is: as wide as the sidebar's mark, and a whole number of points tall, where a mark's own
/// box is a fraction more, since the menu bar is given an image, which is whole pixels.
pub fn template_mark_size() -> gpui_kit::Size<Pixels> {
    size(Size::Row.width(), px(16.))
}

/// A chat's mark, painted within `bounds`, as [`chat_mark`] draws it. Returns whether it moves, so what paints it asks
/// for the next frame.
pub(crate) fn paint_chat_mark(signal: Signal, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
    Painted::now(signal, Work::NoPr, cx).paint(bounds, window, cx)
}

/// The mark in `color` with nothing on it, holding still, as an empty state draws it: copper, the brand, for what's
/// missing, and red for what failed. The app icon is the same fan, drawn for each of its sizes.
pub(crate) fn still(width: Pixels, color: Hsla) -> impl IntoElement {
    sized(drawn(Painted { signal: Signal::Idle, color, hub: unlit(color), t: STILL_S, moves: false }), width)
}

/// A turntable, or a ring's hub, with nothing to say: in the dots' colour, and quieter than them.
#[expect(clippy::disallowed_methods, reason = "the mark's own drawing, whose hub is its fan's colour, quieter")]
pub(crate) fn unlit(fan: Hsla) -> Hsla {
    fan.opacity(0.6)
}

/// A mark as it's painted at a moment: its fan's colour, its turntable's, and how far through its motion it is.
#[derive(Clone, Copy)]
struct Painted {
    signal: Signal,
    color: Hsla,
    hub: Hsla,
    t: f64,
    moves: bool,
}

impl Painted {
    /// A mark of `work` saying `signal`, as it is now.
    #[expect(
        clippy::disallowed_methods,
        reason = "the mark's own drawing, whose hub glows while it's at work in the background"
    )]
    fn now(signal: Signal, work: Work, cx: &App) -> Self {
        let colors = colors(cx);
        // Only the pull request colours the fan, so its colour means one thing. A reply nobody has read, or a question
        // waiting on an answer, isn't on the mark at all: the name beside it says to look.
        let color = work.fan(colors);
        let hub = match signal {
            Signal::Failed => colors.stopped,
            Signal::Background => colors.text.opacity(LIGHT),
            Signal::Idle | Signal::SettingUp | Signal::Working => unlit(color),
        };
        let moves = matches!(signal, Signal::Working | Signal::Background | Signal::SettingUp) && clock::moving(cx);
        let t = if moves { clock::elapsed(cx) } else { STILL_S };
        Painted { signal, color, hub, t, moves }
    }

    /// Paints it within `bounds`, and returns whether it moves.
    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
        let Painted { signal, color, hub, t, moves } = self;
        let light = colors(cx).text;
        fan::in_one_layer(window, |window| paint(bounds, signal, color, hub, light, t, window));
        moves
    }
}

/// How big a mark `width` wide is, for `room`, which holds it.
pub(crate) fn sized<E: Styled>(room: E, width: Pixels) -> E {
    room.flex_none().w(width).h(width * ASPECT)
}

/// What draws `painted`, in whatever room it's given.
fn drawn(painted: Painted) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            // Drawn again on the display's next frame, for as long as it's on screen and moving.
            if painted.paint(bounds, window, cx) {
                window.request_animation_frame();
            }
        },
    )
}

#[expect(
    clippy::disallowed_methods,
    reason = "the mark's own drawing, whose dots are as bright as its motion makes them"
)]
fn paint(bounds: Bounds<Pixels>, signal: Signal, color: Hsla, hub: Hsla, light: Hsla, t: f64, window: &mut Window) {
    let dot = |window: &mut Window, dot: &Dot, rows: usize, radius: Pixels| {
        let (base, glow) = brightness(signal, dot, rows, t);
        fan::disc(window, dot.at, radius, color.opacity(base));
        if glow > 0.01 {
            fan::disc(window, dot.at, radius, light.opacity(glow * LIGHT));
        }
    };
    let (center, turntable) = if small_fan::draws(bounds.size.width, Reach::now()) {
        let fan = SmallFan::within(bounds, window.scale_factor());
        fan.dots().for_each(|at| dot(window, &at, fan.rows(), fan.dot()));
        (fan.center(), fan.turntable())
    } else {
        let fan = Fan::within(bounds);
        fan.dots().for_each(|at| dot(window, &at, fan.rows, fan.dot));
        (fan.center, fan.turntable())
    };
    turntable.paint(window, center, hub);
}

/// How strongly a dot of a fan of `rows` shows its colour, and how much of the agent's white light is on it, at `t`
/// seconds.
fn brightness(signal: Signal, dot: &Dot, rows: usize, t: f64) -> (f32, f32) {
    let row = as_f32(dot.row);
    match signal {
        Signal::Working => (1.0, light_on(dot.along, dot.row, phase(t, SWEEP_S) * 1.5 - 0.25, trail(rows))),
        Signal::Background if dot.row == 0 => (1.0, light_on(dot.along, 0, phase(t, BACKGROUND_S) * 1.5 - 0.25, 0.0)),
        Signal::SettingUp if dot.along + row * 0.04 < phase(t, BUILD_S) * 1.25 => (1.0, 0.4),
        Signal::SettingUp => (0.2, 0.0),
        Signal::Idle | Signal::Background | Signal::Failed => (1.0, 0.0),
    }
}

/// How much of the agent's light is on a dot `along` the fan in `row`, from 0 to 1, when the light is at `sweep` along
/// the inner row: full on the dot under it and fading out to either side, with each row out `trail` further behind.
pub(crate) fn light_on(along: f32, row: usize, sweep: f32, trail: f32) -> f32 {
    (1.0 - (along - (sweep - as_f32(row) * trail)).abs() * 3.5).clamp(0.0, 1.0)
}

/// How far along the fan each row of a fan of `rows` trails the one inside it, so the outer row is [`TRAIL`] behind
/// the inner. A fan of one row has none to trail.
pub(crate) fn trail(rows: usize) -> f32 {
    TRAIL / as_f32(rows.saturating_sub(1).max(1))
}

/// How far through a motion that repeats every `period_s` seconds it is, from 0 to 1, at `t` seconds.
#[expect(clippy::cast_possible_truncation, reason = "a fraction from 0 to 1")]
pub(crate) fn phase(t: f64, period_s: f64) -> f32 {
    (t / period_s).fract() as f32
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{Fan, LIGHT, STILL_S, Signal, SmallFan, brightness, trail};
    use crate::fan::ASPECT;
    use crate::small_fan::{ONE_ROW, TWO_ROWS};

    #[test]
    fn only_an_agent_with_something_running_moves_the_mark() {
        let fan = Fan::within(Bounds::new(point(px(0.), px(0.)), size(px(60.), px(37.2))));
        let at = |signal, t| fan.dots().map(|dot| brightness(signal, &dot, fan.rows, t)).collect::<Vec<_>>();

        for still in [Signal::Idle, Signal::Failed] {
            assert_eq!(at(still, 0.3), at(still, 1.7), "{still:?} moved");
        }
        for moving in [Signal::Working, Signal::Background, Signal::SettingUp] {
            assert_ne!(at(moving, 0.3), at(moving, 1.7), "{moving:?} held still");
        }
    }

    #[test]
    fn the_outer_row_trails_the_inner_as_far_whatever_the_rows() {
        for rows in 2..=9_u8 {
            let outer = trail(usize::from(rows)) * f32::from(rows - 1);

            assert!((outer - 0.18).abs() < 1e-6, "{rows} rows: the outer row is {outer} behind");
        }
        assert!(trail(1).is_finite(), "one row has none to trail");
    }

    #[test]
    fn a_small_mark_held_still_is_lit_as_the_design_draws_it() {
        for still in [TWO_ROWS, ONE_ROW] {
            let box_ = Bounds::new(point(px(0.), px(0.)), size(px(still.width), px(still.width * ASPECT)));
            let fan = SmallFan::within(box_, still.scale);
            let of = |signal| {
                Vec::from_fn(fan.rows(), |row| {
                    let dots = fan.dots().filter(|dot| dot.row == row);
                    dots.map(|dot| brightness(signal, &dot, fan.rows(), STILL_S)).collect::<Vec<_>>()
                })
            };
            let light = |signal| of(signal).into_iter().flatten().map(|(_, glow)| glow * LIGHT).collect::<Vec<_>>();
            let near = |drawn: Vec<f32>, approved: &[&[f32]]| {
                let approved: Vec<f32> = approved.iter().flat_map(|row| row.iter().copied()).collect();
                drawn.len() == approved.len() && drawn.iter().zip(&approved).all(|(a, b)| (a - b).abs() < 5e-4)
            };

            assert!(near(light(Signal::Working), still.working), "working: {:?}", light(Signal::Working));
            assert!(near(light(Signal::Background), still.background), "background: {:?}", light(Signal::Background));
            let built: Vec<usize> =
                of(Signal::SettingUp).iter().map(|row| row.iter().filter(|(base, _)| *base > 0.5).count()).collect();
            assert_eq!(built, still.set_up, "set up, of {} rows", fan.rows());
            assert!(light(Signal::Idle).iter().chain(&light(Signal::Failed)).all(|glow| *glow == 0.0));
        }
    }

    #[test]
    fn work_in_the_background_lights_only_the_inner_row() {
        let fan = Fan::within(Bounds::new(point(px(0.), px(0.)), size(px(60.), px(37.2))));
        let lit =
            |signal, t| fan.dots().filter(|dot| brightness(signal, dot, fan.rows, t).1 > 0.0).map(|dot| dot.row).max();

        for t in [0.3, 0.9, 1.7, 2.6] {
            assert_eq!(lit(Signal::Background, t), Some(0), "at {t}");
        }
        assert!(lit(Signal::Working, 0.9) > Some(0), "a working agent's reaches the rows outside it");
    }
}
