//! A small fan where it's painted: its layout, placed on a window's pixels.

use std::rc::Rc;

use gpui_kit::{Bounds, Pixels, Point, point, px};

use super::layout::{self, Layout};
use crate::fan::{Dot, Turntable, as_f32};
use crate::traits::Reach;
use crate::whole_pixels::{in_pixels, in_points, on_whole_pixels, whole};

/// The widest mark that's drawn as the small fan.
const WIDEST: Pixels = px(32.);

/// Whether a mark `width` wide is drawn as the small fan at `reach`: up to 32 wide, at a desk. A handheld's marks
/// keep the big fan's four rows, since how they're drawn there isn't decided.
pub(crate) fn draws(width: Pixels, reach: Reach) -> bool {
    match reach {
        Reach::Desk => width <= WIDEST,
        Reach::Handheld => false,
    }
}

/// A small fan in a window.
pub(crate) struct SmallFan {
    pub(super) layout: Rc<Layout>,
    /// The fan's middle, in the display's pixels from the window's corner: on a pixel's middle where a dot is an odd
    /// number of pixels wide, and on the corner of four where it's even.
    pub(super) middle: (f32, f32),
    /// The display's pixels to a point.
    scale: f32,
}

impl SmallFan {
    /// The fan that fills `bounds` across, in a window with `scale` pixels to a point. As the big fan is, it's in the
    /// middle of the box top to bottom, from the top of the outer row to the bottom of the turntable. Across, it's in
    /// the middle to within half a pixel: a box an even number of pixels wide has its middle between two, where a fan
    /// of odd dots can't be, so that fan is half a pixel to the left.
    pub(crate) fn within(bounds: Bounds<Pixels>, scale: f32) -> Self {
        let (wide, tall) = (in_pixels(bounds.size.width, scale), in_pixels(bounds.size.height, scale));
        let (left, top) = (in_pixels(bounds.origin.x, scale), in_pixels(bounds.origin.y, scale));
        let layout = Layout::of(whole(wide));
        let dot = f32::from(layout.dot);
        let (up, down) = layout.reach();
        // A little past the middle pixel's own middle, so a width's two cases round the same way every time.
        let across = left + (wide - 1.0) / 2.0 + 0.01;
        let middle = (on_whole_pixels(across, dot), on_whole_pixels(top + (tall + up - down) / 2.0, dot));
        SmallFan { layout, middle, scale }
    }

    /// Each dot, the inner row first, as [`crate::fan::Fan::dots`] gives the big fan's.
    pub(crate) fn dots(&self) -> impl Iterator<Item = Dot> + '_ {
        self.layout.rows.iter().enumerate().flat_map(move |(row, dots)| {
            dots.iter().enumerate().map(move |(j, (right, down))| Dot {
                at: self.at(f32::from(*right), f32::from(*down)),
                along: as_f32(j) / as_f32(dots.len() - 1),
                row,
            })
        })
    }

    pub(crate) fn rows(&self) -> usize {
        self.layout.rows.len()
    }

    /// Every dot's radius.
    pub(crate) fn dot(&self) -> Pixels {
        self.half(self.layout.dot)
    }

    pub(crate) fn center(&self) -> Point<Pixels> {
        self.at(0.0, 0.0)
    }

    pub(crate) fn turntable(&self) -> Turntable {
        match self.layout.turntable {
            layout::Turntable::Ring { ring, line, pivot } => Turntable {
                radius: self.half(ring),
                line: Some(in_points(f32::from(line), self.scale)),
                hub: self.half(pivot),
            },
            layout::Turntable::Solid(across) => {
                Turntable { radius: self.half(across), line: None, hub: self.half(across) }
            }
        }
    }

    /// The place `right` and `down` pixels from the fan's middle, in the window.
    fn at(&self, right: f32, down: f32) -> Point<Pixels> {
        point(in_points(self.middle.0 + right, self.scale), in_points(self.middle.1 + down, self.scale))
    }

    /// Half of `across` pixels, as a length: the radius of something that far across.
    fn half(&self, across: i16) -> Pixels {
        in_points(f32::from(across) / 2.0, self.scale)
    }
}
