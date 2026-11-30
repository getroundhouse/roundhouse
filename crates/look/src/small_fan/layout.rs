//! Where a small fan's dots and its turntable go, on a display's own pixels. Every length here is a whole number of
//! them, and every place is that far from the fan's middle, right and down.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::rc::Rc;

use super::row;
use crate::fan::{MORE, as_f32};
use crate::whole_pixels::{of_parity, whole};

/// The dots in the inner row. Each row out has four more, as in every fan, so the outer row has 11.
const FIRST: usize = 7;
/// A dot's radius, as a share of the space between dots along a row: more of it than the big fan's dots take, so
/// each is as big as its row has room for.
const DOT: f32 = 0.37;
/// The clear space a dot's width leaves along its row, at least: well over a pixel, so neighbours keep a clear pixel
/// between them once each is moved onto whole pixels.
const CLEAR: f32 = 1.4;
/// How wide two rows' dots have to be. Where they'd be narrower, as beside text on a display with one pixel to a
/// point, the fan has the inner row alone, whose dots have the whole width to space out along.
const LEAST_DOT: i16 = 2;
/// The turntable's ring, to its outer edge, its line, and its pivot's radius, as shares of the fan's width. The big
/// fan's are finer, and at this size would be lost among the dots.
const RING: f32 = 0.10;
const LINE: f32 = 0.032;
const PIVOT: f32 = 0.034;

/// A small fan laid out on a display's pixels.
pub(super) struct Layout {
    /// How wide a dot is. The fan's middle is on a pixel's middle when it's odd, and on the corner of four when even,
    /// so every dot covers whole pixels.
    pub(super) dot: i16,
    /// Each row's dots, the inner row first, from the left end over the top to the right.
    pub(super) rows: Vec<Vec<(i16, i16)>>,
    pub(super) turntable: Turntable,
}

/// A small fan's turntable, around the fan's middle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Turntable {
    /// A ring `ring` across, with a line `line` thick, around a pivot `pivot` across, each as odd or as even as a dot,
    /// with at least a clear pixel between the ring and the pivot.
    Ring { ring: i16, line: i16, pivot: i16 },
    /// A disc this far across, where a ring would leave no clear pixel around its pivot.
    Solid(i16),
}

impl Turntable {
    /// How far across it is.
    pub(super) fn across(self) -> i16 {
        match self {
            Turntable::Ring { ring, .. } => ring,
            Turntable::Solid(across) => across,
        }
    }

    fn of(wide: f32, dot: i16) -> Self {
        let odd = dot % 2 == 1;
        let ring = of_parity(2.0 * RING * wide, odd);
        let line = (LINE * wide).round().max(1.0);
        // As wide as its share, short of crowding the ring.
        let pivot = of_parity(2.0 * PIVOT * wide, odd).min(ring - 2.0 * line - 2.0);
        if pivot < 1.0 || ring - 2.0 * line - pivot < 2.0 {
            Turntable::Solid(whole(ring))
        } else {
            Turntable::Ring { ring: whole(ring), line: whole(line), pivot: whole(pivot) }
        }
    }
}

thread_local! {
    /// Each width's layout, worked out once. Choosing a row's radius tries dozens of them, which is far more than a
    /// moving mark can spend on every frame, and a window draws marks of only a few widths.
    static LAID: RefCell<HashMap<i16, Rc<Layout>>> = RefCell::default();
}

impl Layout {
    /// The layout of a fan `wide` pixels wide.
    pub(super) fn of(wide: i16) -> Rc<Self> {
        LAID.with_borrow_mut(|laid| laid.entry(wide).or_insert_with(|| Rc::new(Layout::worked_out(wide))).clone())
    }

    fn worked_out(wide: i16) -> Self {
        let wide = f32::from(wide);
        let rows = if sized(wide, 2).1 < LEAST_DOT { 1 } else { 2 };
        let (spacing, dot) = sized(wide, rows);
        // The furthest out a dot's middle can be with the whole dot inside the fan's width.
        let room = ((wide - f32::from(dot)) / 2.0).floor() + 0.49;
        let rows = (0..rows)
            .map(|row| {
                let count = FIRST + MORE * row;
                let ideal = (spacing * as_f32(count - 1) / PI).min(room);
                row::on_pixels(count, ideal, room, f32::from(dot))
            })
            .collect();
        Layout { dot, rows, turntable: Turntable::of(wide, dot) }
    }

    /// How far the fan reaches above its middle, to the top of the outer row's dots, and below it, to the bottom of
    /// the turntable, each in halves of a pixel, since a dot's middle can be on a pixel's.
    pub(super) fn reach(&self) -> (f32, f32) {
        let top = self.rows.iter().flatten().map(|(_, down)| -down).max().unwrap_or(0);
        (f32::from(top) + f32::from(self.dot) / 2.0, f32::from(self.turntable.across()) / 2.0)
    }
}

/// The space between dots along a row, by the fan's rule, and how wide a dot is, in a fan `wide` pixels wide with
/// `rows` rows. The outer row's dots reach the fan's edge, with no margin outside them.
fn sized(wide: f32, rows: usize) -> (f32, i16) {
    let spaces = as_f32(FIRST - 1 + MORE * (rows - 1));
    let outer = wide * 0.5 / (1.0 + DOT * PI / spaces);
    let spacing = outer * PI / spaces;
    (spacing, whole((2.0 * spacing * DOT).round().min((spacing - CLEAR).floor()).max(1.0)))
}
