use gpui_kit::{App, Bounds, Hsla, IntoElement, Pixels, RenderOnce, Styled, Window, black, canvas, px, size};

use crate::IconSize;
use crate::dimensions::Reach;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Size {
    Row,
    /// As big as a large icon, so a call's icon and the working line's mark take one place, and the words after them
    /// line up.
    Inline,
}

impl Size {
    pub fn width(self, window: &Window) -> Pixels {
        self.width_at(Reach::of(window))
    }

    pub(crate) const fn width_at(self, reach: Reach) -> Pixels {
        match self {
            Size::Row => px(26.0),
            Size::Inline => IconSize::Large.size_at(reach),
        }
    }
}

use crate::clock;
use crate::colors::colors;
use crate::fan::{self, ASPECT, Dot, Fan, as_f32};
use crate::small_fan::{self, SmallFan};
use crate::work::Work;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Signal {
    Idle,
    SettingUp,
    Working,
    /// Its turn has ended with something still running that isn't the agent's own work, such as a command or a
    /// monitor.
    Background,
    Failed,
}

/// Catches a working mark with its light on the fan.
pub(crate) const STILL_S: f64 = 0.9;
const SWEEP_S: f64 = 2.4;
pub(crate) const WORKING_S: f64 = crate::motion::WORKING.as_secs_f64();
const BUILD_S: f64 = 4.8;
pub(crate) const TRAIL: f32 = 0.18;
pub(crate) const LIGHT: f32 = 0.92;

pub fn mark(signal: Signal, work: Work, size: Size, cx: &App) -> impl IntoElement {
    MarkBox::new(drawn(Painted::now(signal, work, cx)), size, Tall::AsTheFan)
}

/// Grey, since a pull request is the workspace's, not one chat's.
pub fn chat_mark(signal: Signal, size: Size, cx: &App) -> impl IntoElement {
    mark(signal, Work::NoPr, size, cx)
}

/// The task ring takes the place of the turntable. The fan stays still.
#[derive(IntoElement)]
pub struct WaitingMark;

impl RenderOnce for WaitingMark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = IconSize::Large.size(window) * 8.0;
        let copper = colors(cx).brand;
        let mark = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let fan = Fan::within(bounds);
                fan::in_one_layer(window, |window| {
                    for dot in fan.dots() {
                        fan::disc(window, dot.at, fan.dot, copper);
                    }
                });
                // The ring covers seven tenths of its box, so a fifth of the width gives it the turntable's diameter.
                let side = bounds.size.width / 5.0;
                let ring = Bounds::centered_at(fan.center, size(side, side));
                if crate::task_ring::paint_task_ring(crate::TaskRing::Running, ring, window, cx) {
                    window.request_animation_frame();
                }
            },
        );
        sized(mark, width)
    }
}

/// The mark in black, for a Mac's menu bar, which shows it as a template image, coloured by how much of each pixel it
/// covers. So its turntable is as strong as its dots.
pub fn template_mark() -> impl IntoElement {
    let ink = black();
    let mark = Painted { signal: Signal::Idle, color: ink, hub: ink, t: STILL_S, moves: false };
    let size = template_mark_size();
    drawn(mark).flex_none().w(size.width).h(size.height)
}

/// A whole number of points tall, a fraction less than a mark's own box, since the menu bar is given an image.
pub fn template_mark_size() -> gpui_kit::Size<Pixels> {
    size(Size::Row.width_at(Reach::Desk), px(16.0))
}

/// Returns whether it moves, so the caller asks for the next frame.
pub(crate) fn paint_mark(signal: Signal, work: Work, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
    Painted::now(signal, work, cx).paint(bounds, window, cx)
}

pub(crate) fn still(width: Pixels, color: Hsla) -> impl IntoElement {
    sized(drawn(Painted { signal: Signal::Idle, color, hub: unlit(color), t: STILL_S, moves: false }), width)
}

#[expect(clippy::disallowed_methods, reason = "the mark's own drawing, whose hub is its fan's colour, quieter")]
pub(crate) fn unlit(fan: Hsla) -> Hsla {
    fan.opacity(0.6)
}

#[derive(Clone, Copy)]
struct Painted {
    signal: Signal,
    color: Hsla,
    hub: Hsla,
    t: f64,
    moves: bool,
}

impl Painted {
    #[expect(
        clippy::disallowed_methods,
        reason = "the mark's own drawing, whose hub glows while it's at work in the background"
    )]
    fn now(signal: Signal, work: Work, cx: &App) -> Self {
        let colors = colors(cx);
        // Only the pull request colours the fan, so its colour means one thing. A reply nobody has read isn't on the
        // mark, since the name beside it says to look.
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

    fn paint(self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
        let Painted { signal, color, hub, t, moves } = self;
        let light = colors(cx).text;
        fan::in_one_layer(window, |window| paint(bounds, signal, color, hub, light, t, window));
        moves
    }
}

pub(crate) fn sized<E: Styled>(room: E, width: Pixels) -> E {
    room.flex_none().w(width).h(width * ASPECT)
}

/// The box a mark of a size is drawn in. It finds how wide that is as it's drawn, which is when it's known which device
/// it's drawn for.
#[derive(IntoElement)]
pub(crate) struct MarkBox<E: Styled + IntoElement + 'static> {
    room: E,
    of: Size,
    tall: Tall,
}

#[derive(Clone, Copy)]
pub(crate) enum Tall {
    /// As tall as the fan is for its width.
    AsTheFan,
    /// A square.
    AsWide,
}

impl<E: Styled + IntoElement + 'static> MarkBox<E> {
    pub(crate) fn new(room: E, of: Size, tall: Tall) -> Self {
        Self { room, of, tall }
    }
}

impl<E: Styled + IntoElement + 'static> RenderOnce for MarkBox<E> {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let width = self.of.width(window);
        match self.tall {
            Tall::AsTheFan => sized(self.room, width),
            Tall::AsWide => self.room.flex_none().size(width),
        }
    }
}

fn drawn(painted: Painted) -> impl IntoElement + Styled {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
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
    let (center, turntable) = if small_fan::draws(bounds.size.width) {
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

/// The opacity of the dot's colour, and how much of the agent's light is on it, at `t` seconds.
fn brightness(signal: Signal, dot: &Dot, rows: usize, t: f64) -> (f32, f32) {
    let row = as_f32(dot.row);
    match signal {
        Signal::Working => (1.0, light_on(dot.along, dot.row, phase(t, SWEEP_S) * 1.5 - 0.25, trail(rows))),
        Signal::Background if dot.row == 0 => (1.0, light_on(dot.along, 0, phase(t, WORKING_S) * 1.5 - 0.25, 0.0)),
        Signal::SettingUp if dot.along + row * 0.04 < phase(t, BUILD_S) * 1.25 => (1.0, 0.4),
        Signal::SettingUp => (0.2, 0.0),
        Signal::Idle | Signal::Background | Signal::Failed => (1.0, 0.0),
    }
}

/// How lit the dot at `along` on row `row` is, from 0 to 1, with the light at `sweep` along the inner row, and each row
/// out `trail` further behind.
pub(crate) fn light_on(along: f32, row: usize, sweep: f32, trail: f32) -> f32 {
    (1.0 - (along - (sweep - as_f32(row) * trail)).abs() * 3.5).clamp(0.0, 1.0)
}

pub(crate) fn trail(rows: usize) -> f32 {
    TRAIL / as_f32(rows.saturating_sub(1).max(1))
}

#[expect(clippy::cast_possible_truncation, reason = "a fraction from 0 to 1")]
pub(crate) fn phase(t: f64, period_s: f64) -> f32 {
    (t / period_s).fract() as f32
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Bounds, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
        TestSupportExt as _, Window, div, point, px, size,
    };

    use super::{Fan, LIGHT, STILL_S, Signal, Size, SmallFan, brightness, mark, trail};
    use crate::dimensions::Reach;
    use crate::fan::ASPECT;
    use crate::small_fan::{ONE_ROW, TWO_ROWS};
    use crate::work::Work;
    use crate::{Combination, DrawnFor as _};

    /// A desk's window with a part of it drawn for a handheld. Both parts' marks are made before either is drawn.
    struct AtBothReaches;

    impl Render for AtBothReaches {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let held =
                |id: &'static str| div().id(id).test_support().child(mark(Signal::Idle, Work::NoPr, Size::Inline, cx));
            let (desk, handheld) = (held("a desk's"), held("a handheld's"));
            div().flex().flex_col().items_start().child(desk).child(Reach::Handheld.around(move |_, _| handheld))
        }
    }

    #[gpui_kit::test]
    fn a_mark_made_before_its_drawn_is_as_wide_as_the_reach_its_drawn_for_has_it(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| crate::theme::apply(crate::Combination::COMPUTER, cx));
        let (_, cx) = cx.add_window_view(|window, cx| {
            Combination::give_the_apps_to(window, cx);
            AtBothReaches
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let wide = [Reach::Desk, Reach::Handheld].map(|reach| Size::Inline.width_at(reach));
        assert_ne!(wide[0], wide[1]);

        let drawn = cx.update(|window, _| ["a desk's", "a handheld's"].map(|id| window.find(id).bounds().size.width));

        assert_eq!(drawn, wide);
    }

    #[test]
    fn only_an_agent_with_something_running_moves_the_mark() {
        let fan = Fan::within(Bounds::new(point(px(0.0), px(0.0)), size(px(60.0), px(37.2))));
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
            let box_ = Bounds::new(point(px(0.0), px(0.0)), size(px(still.width), px(still.width * ASPECT)));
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
        let fan = Fan::within(Bounds::new(point(px(0.0), px(0.0)), size(px(60.0), px(37.2))));
        let lit =
            |signal, t| fan.dots().filter(|dot| brightness(signal, dot, fan.rows, t).1 > 0.0).map(|dot| dot.row).max();

        for t in [0.3, 0.9, 1.7, 2.6] {
            assert_eq!(lit(Signal::Background, t), Some(0), "at {t}");
        }
        assert!(lit(Signal::Working, 0.9) > Some(0), "a working agent's reaches the rows outside it");
    }
}
