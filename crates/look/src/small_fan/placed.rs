use std::rc::Rc;

use gpui_kit::{Bounds, Pixels, Point, point, px};

use super::layout::{self, Layout};
use crate::fan::{Dot, Turntable, as_f32};
use crate::traits::Reach;
use crate::whole_pixels::{in_pixels, in_points, on_whole_pixels, whole};

const WIDEST: Pixels = px(32.);

/// A handheld's marks keep the big fan's four rows, since how they're drawn there isn't decided.
pub(crate) fn draws(width: Pixels, reach: Reach) -> bool {
    match reach {
        Reach::Desk => width <= WIDEST,
        Reach::Handheld => false,
    }
}

pub(crate) struct SmallFan {
    pub(super) layout: Rc<Layout>,
    /// On a pixel's middle where a dot is an odd number of pixels wide, and on the corner of four where it's even.
    pub(super) middle: (f32, f32),
    scale: f32,
}

impl SmallFan {
    /// Across, it's in the middle to within half a pixel: a fan of odd dots can't have its middle between two pixels,
    /// so in a box an even number wide it's half a pixel to the left.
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

    fn at(&self, right: f32, down: f32) -> Point<Pixels> {
        point(in_points(self.middle.0 + right, self.scale), in_points(self.middle.1 + down, self.scale))
    }

    fn half(&self, across: i16) -> Pixels {
        in_points(f32::from(across) / 2.0, self.scale)
    }
}
