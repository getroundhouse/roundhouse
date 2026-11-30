//! A background task's ring: a small circle of dots around a hub, beside what the agent said it's for. It's the
//! fan's turntable on its own, so the fan stays the agent's, one to a chat. The app's own work in the background, such
//! as a check for updates, has one too.

use std::f32::consts::TAU;

use gpui_kit::{App, Bounds, Hsla, IntoElement, Pixels, Point, Styled, Window, canvas, point};

use crate::clock;
use crate::colors::colors;
use crate::fan::{self, as_f32};
use crate::mark::{BACKGROUND_S, LIGHT, STILL_S, Size, phase, unlit};
use crate::whole_pixels::{in_pixels, in_points, odd, of_parity, on_whole_pixels};

/// Whether a background task, or the app's own work in the background, is doing something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TaskRing {
    /// Running, such as a command or a subagent. A white light goes round the ring.
    Running,
    /// Watching for something, as a monitor does. The ring holds still with its hub lit, since nothing is being done.
    Watching,
}

/// Ten, so one dot is at the top, one at the bottom, and none on the line across the middle.
const DOTS: usize = 10;
/// The ring's radius, a dot's and a lit hub's, as shares of the box's width.
const RADIUS: f32 = 0.3;
const DOT: f32 = 0.053;
const LIT_HUB: f32 = 0.082;
/// How much of the ring the light's tail takes, behind the dot it's on.
const TAIL: f32 = 1.0 / 3.0;
/// How strongly a watching ring's dots show, so its hub is what's seen.
const WATCHING: f32 = 0.75;
/// How far past its share of the width a ring's radius may go for its dots to stay apart, in pixels, and in what steps
/// it's tried.
const FURTHER: u8 = 40;
const STEP: f32 = 0.05;

/// The ring for one background task, or a piece of the app's own work, as wide as a mark beside text, so what follows
/// lines up with the working line's.
pub fn task_ring(ring: TaskRing, cx: &App) -> impl IntoElement {
    let t = (ring == TaskRing::Running && clock::moving(cx)).then(|| clock::elapsed(cx));
    let drawn = canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            // Drawn again on the display's next frame, for as long as it's on screen and moving.
            if paint_at(ring, t, bounds, window, cx) {
                window.request_animation_frame();
            }
        },
    );
    sized(drawn)
}

/// A task's ring, painted within `bounds`, as [`task_ring`] draws it. Returns whether it moves, so what paints it asks
/// for the next frame.
pub(crate) fn paint_task_ring(ring: TaskRing, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
    let t = (ring == TaskRing::Running && clock::moving(cx)).then(|| clock::elapsed(cx));
    paint_at(ring, t, bounds, window, cx)
}

/// How big a ring is, for `room`, which holds it.
pub(crate) fn sized<E: Styled>(room: E) -> E {
    room.flex_none().size(Size::Inline.width())
}

/// Paints the ring at `t` seconds, `None` while it holds still, and returns whether it moves.
fn paint_at(ring: TaskRing, t: Option<f64>, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) -> bool {
    let colors = colors(cx);
    let turned = phase(t.unwrap_or(STILL_S), BACKGROUND_S);
    fan::in_one_layer(window, |window| paint(bounds, ring, colors.text_faint, colors.text, turned, window));
    t.is_some()
}

#[expect(
    clippy::disallowed_methods,
    reason = "the ring's own drawing, as the mark's, whose dots are as bright as its motion makes them"
)]
fn paint(bounds: Bounds<Pixels>, ring: TaskRing, color: Hsla, light: Hsla, turned: f32, window: &mut Window) {
    let placed = Placed::within(bounds, window.scale_factor());
    let (dot, center) = (placed.half(placed.dot), placed.at((0.0, 0.0)));
    for index in 0..DOTS {
        let at = placed.at(placed.dot_from_middle(index));
        match ring {
            TaskRing::Running => {
                fan::disc(window, at, dot, color);
                let glow = light_on(as_f32(index) / as_f32(DOTS), turned);
                if glow > 0.01 {
                    fan::disc(window, at, dot, light.opacity(glow * LIGHT));
                }
            }
            TaskRing::Watching => fan::disc(window, at, dot, color.opacity(WATCHING)),
        }
    }
    match ring {
        TaskRing::Running => fan::disc(window, center, dot, unlit(color)),
        TaskRing::Watching => fan::disc(window, center, placed.half(placed.lit_hub), light.opacity(LIGHT)),
    }
}

/// A ring in a window, laid out on the display's own pixels, so every dot is the same size and the hub is in the
/// ring's middle. Painted where its shares of the width put it, each dot and the hub would have its edges rounded to
/// whole pixels one at a time, and come out different sizes and off the middle.
struct Placed {
    /// The ring's middle, in the display's pixels from the window's corner: on a pixel's middle where a dot is an odd
    /// number of pixels wide, and on the corner of four where it's even.
    middle: (f32, f32),
    /// How wide a dot is, and a lit hub, which is as odd or as even as a dot, in pixels.
    dot: f32,
    lit_hub: f32,
    /// How far out the dots' middles are, before each is moved onto a whole pixel.
    radius: f32,
    /// The display's pixels to a point.
    scale: f32,
}

impl Placed {
    /// The ring in the middle of `bounds`, to within half a pixel, in a window with `scale` pixels to a point.
    fn within(bounds: Bounds<Pixels>, scale: f32) -> Self {
        let (wide, tall) = (in_pixels(bounds.size.width, scale), in_pixels(bounds.size.height, scale));
        let (left, top) = (in_pixels(bounds.origin.x, scale), in_pixels(bounds.origin.y, scale));
        let dot = (2.0 * DOT * wide).round().max(1.0);
        let radius = radius_for(RADIUS * wide, dot);
        // A little past the middle pixel's own middle, so a width's two cases round the same way every time.
        let middle = |from: f32, across: f32| on_whole_pixels(from + (across - 1.0) / 2.0 + 0.01, dot);
        Placed {
            middle: (middle(left, wide), middle(top, tall)),
            dot,
            lit_hub: of_parity(2.0 * LIT_HUB * wide, odd(dot)),
            radius,
            scale,
        }
    }

    /// How far the middle of dot `index` is from the ring's, right and down, counting clockwise from the top.
    fn dot_from_middle(&self, index: usize) -> (f32, f32) {
        from_middle(self.radius, index)
    }

    /// The place `from_middle` pixels from the ring's middle, right and down, in the window.
    fn at(&self, from_middle: (f32, f32)) -> Point<Pixels> {
        point(
            in_points(self.middle.0 + from_middle.0, self.scale),
            in_points(self.middle.1 + from_middle.1, self.scale),
        )
    }

    /// Half of `across` pixels, as a length: the radius of something that far across.
    fn half(&self, across: f32) -> Pixels {
        in_points(across / 2.0, self.scale)
    }
}

/// How far the middle of dot `index` of a ring `radius` out is from the ring's, right and down, in whole pixels,
/// counting clockwise from the top. A quarter of the ring is placed and the rest mirrors it, so rounding can't make its
/// sides differ.
fn from_middle(radius: f32, index: usize) -> (f32, f32) {
    let half = DOTS / 2;
    let (index, on_the_left) = if index > half { (DOTS - index, true) } else { (index, false) };
    let (index, below) = if index > half / 2 { (half - index, true) } else { (index, false) };
    let angle = TAU * (as_f32(index) / as_f32(DOTS) - 0.25);
    let right = if index == 0 { 0.0 } else { (radius * angle.cos()).round() };
    let down = (radius * angle.sin()).round();
    (if on_the_left { -right } else { right }, if below { -down } else { down })
}

/// A ring's radius, for dots `dot` pixels wide: its `share` of the width, or the nearest to it further out at which
/// every dot has a clear pixel between it and the next. At their share they touch only where a ring is at its
/// smallest, at a desk on a display with one pixel to a point.
fn radius_for(share: f32, dot: f32) -> f32 {
    let apart = |radius: f32| {
        let between = |index: usize| {
            let (a, b) = (from_middle(radius, index), from_middle(radius, index + 1));
            (a.0 - b.0).hypot(a.1 - b.1)
        };
        // A quarter's neighbours, which the rest mirror: from the top to the first dot past the line across.
        (0..=DOTS / 4).map(between).fold(f32::MAX, f32::min)
    };
    let further = (0..=FURTHER).map(|step| share + f32::from(step) * STEP);
    further.into_iter().find(|radius| apart(*radius) >= dot + 1.0).unwrap_or(share)
}

/// How much of the light is on the dot `around` the ring, from 0 to 1, when the light has `turned` that far: full on
/// the dot under it, fading out behind it, and none ahead.
fn light_on(around: f32, turned: f32) -> f32 {
    let behind = (turned - around).rem_euclid(1.0);
    (1.0 - behind / TAIL).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, point, px, size};

    use super::{DOTS, Placed, light_on};
    use crate::fan::as_f32;

    /// A ring as wide as a mark beside text at a desk and on a handheld, at each of a display's usual scales, with its
    /// corner between pixels, as a list scrolled part of a pixel puts it.
    fn rings() -> impl Iterator<Item = (f32, f32, Placed)> {
        let scales = [1.0_f32, 1.25, 1.5, 1.75, 2.0, 3.0];
        [16.0_f32, 22.0].into_iter().flat_map(move |width| {
            scales.into_iter().map(move |scale| {
                let bounds = Bounds::new(point(px(40.3), px(17.7)), size(px(width), px(width)));
                (width, scale, Placed::within(bounds, scale))
            })
        })
    }

    #[test]
    fn every_dot_and_the_hub_cover_whole_pixels_inside_the_ring_s_box() {
        for (width, scale, ring) in rings() {
            let (left, top) = ((40.3 * scale).round(), (17.7 * scale).round());
            let side = (width * scale).round();
            let whole = |pixels: f32| (pixels - pixels.round()).abs() < 1e-3;

            for across in [ring.dot, ring.lit_hub] {
                assert!(whole(across) && whole(ring.middle.0 - across / 2.) && whole(ring.middle.1 - across / 2.));
            }
            for index in 0..DOTS {
                let (right, down) = ring.dot_from_middle(index);
                let (x, y) = (ring.middle.0 + right - left, ring.middle.1 + down - top);
                let inside = |at: f32| at - ring.dot / 2. >= 0. && at + ring.dot / 2. <= side;
                assert!(whole(right) && whole(down) && inside(x) && inside(y), "{width} wide at {scale}: dot {index}");
            }
        }
    }

    #[test]
    fn every_dot_is_clear_of_the_others_and_of_the_hub_and_the_ring_is_the_same_on_every_side() {
        for (width, scale, ring) in rings() {
            let dots: Vec<(f32, f32)> = (0..DOTS).map(|index| ring.dot_from_middle(index)).collect();

            for (i, a) in dots.iter().enumerate() {
                for b in &dots[i + 1..] {
                    let apart = (a.0 - b.0).hypot(a.1 - b.1);
                    assert!(apart >= ring.dot + 1., "{width} wide at {scale}: dots at {a:?} and {b:?} touch");
                }
                let from_hub = a.0.abs().max(a.1.abs()) - ring.dot / 2. - ring.lit_hub / 2.;
                assert!(from_hub >= 1., "{width} wide at {scale}: the dot at {a:?} is {from_hub} from the hub");
                assert!(dots.contains(&(-a.0, a.1)) && dots.contains(&(a.0, -a.1)), "{width} wide at {scale}: {a:?}");
                // On the whole pixel nearest where the circle puts it.
                let angle = std::f32::consts::TAU * (as_f32(i) / as_f32(DOTS) - 0.25);
                let off = ((a.0 - ring.radius * angle.cos()).abs()).max((a.1 - ring.radius * angle.sin()).abs());
                assert!(off <= 0.5 + 1e-3, "{width} wide at {scale}: the dot at {a:?} is {off} from the circle");
            }
            // Only the smallest ring, on a display with one pixel to a point, is further out than its share.
            let share = super::RADIUS * (width * scale).round();
            let further = ring.radius - share;
            let expected = if (width, scale) == (16., 1.) { 0.5..1.0 } else { -0.01..0.01 };
            assert!(expected.contains(&further), "{width} wide at {scale}: {further} past its share");
        }
    }

    #[test]
    fn the_light_goes_round_with_a_tail_behind_it() {
        let lit = |turned: f32| Vec::from_fn(DOTS, |dot| light_on(as_f32(dot) / as_f32(DOTS), turned));

        let at_the_third = lit(0.3);
        assert!((at_the_third[3] - 1.0).abs() < 1e-5, "{at_the_third:?}");
        assert!(at_the_third[2] > at_the_third[1] && at_the_third[1] > at_the_third[0], "{at_the_third:?}");
        assert!(at_the_third[4..].iter().all(|glow| *glow == 0.0), "none ahead: {at_the_third:?}");
        // Round the top: the tail reaches back past the first dot to the last ones.
        let at_the_first = lit(0.0);
        assert!(at_the_first[0] > at_the_first[9] && at_the_first[9] > at_the_first[8], "{at_the_first:?}");
        assert!(at_the_first[8] > 0.0, "{at_the_first:?}");
    }
}
