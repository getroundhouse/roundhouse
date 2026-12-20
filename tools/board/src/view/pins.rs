//! Where each note goes and the line from it to what it's pinned to. A note written straight in the board goes in a
//! column beside what holds what it's pinned to, level with it; any other is drawn where it's written. Both are placed
//! from a layout of the board drawn once before, since what a note is pinned to is only somewhere once it's laid out.

use std::collections::HashMap;

use gpui_kit::{Bounds, Pixels, Point, Size, point, px};

use super::measured::Measured;
use crate::model::{Address, Board, Note, Step, elements};

/// The board's notes, and once the board is measured, where each goes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pins {
    /// Each note written straight in the board and not placed at a point, by what it's drawn beside.
    beside: HashMap<Address, Vec<(Address, Note)>>,
    /// Every note, by its address, with what it's pinned to's.
    notes: Vec<(Address, Address)>,
    pub(crate) placed: Option<Placement>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placement {
    /// Each note in a column's, from the top of its column.
    pub(super) tops: HashMap<Address, Pixels>,
    /// Each column's height, by what it's beside.
    pub(super) columns: HashMap<Address, Pixels>,
    pub(crate) lines: Vec<Line>,
    /// How big the board's ground is at least, to hold what's placed at a point.
    pub(super) extent: Size<Pixels>,
}

impl Placement {
    /// Whether applying this placement changes any box's layout (column notes or an extent past `drawn`).
    /// Lines are drawn as absolute overlays and move no element.
    pub(crate) fn affects_layout(&self, drawn: Size<Pixels>) -> bool {
        !self.tops.is_empty()
            || !self.columns.is_empty()
            || self.extent.width > drawn.width
            || self.extent.height > drawn.height
    }
}

/// A note's line, from the dot on what it's pinned to, in the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Line {
    pub(crate) note: Address,
    pub(crate) on: Address,
    pub(crate) dot: Point<Pixels>,
    /// Each from one end to the other, across, then down or up, then across, or the other way round.
    pub(crate) segments: Vec<(Point<Pixels>, Point<Pixels>)>,
}

/// Between notes in a column, and their least room from what's above.
const APART: Pixels = px(8.0);
/// How far a line's ends keep from a box's corners.
const INSET: Pixels = px(6.0);

impl Pins {
    pub(crate) fn of(board: &Board) -> Self {
        let all = elements(board);
        let mut pins = Pins::default();
        for walked in &all {
            let Some(note) = walked.element.note() else { continue };
            let Some(target) = all.iter().find(|each| each.element.id() == Some(&note.on)) else { continue };
            pins.notes.push((walked.address.clone(), target.address.clone()));
            if walked.top && note.at.is_none() {
                let holder = target.holder.clone().unwrap_or_default();
                pins.beside.entry(holder).or_default().push((walked.address.clone(), note.clone()));
            }
        }
        pins
    }

    /// The notes drawn in a column beside what `holder` holds.
    pub(super) fn beside(&self, holder: &Address) -> &[(Address, Note)] {
        self.beside.get(holder).map_or(&[], Vec::as_slice)
    }

    /// Whether the note at `address` is drawn in a column rather than where it's written.
    pub(crate) fn in_a_column(&self, address: &Address) -> bool {
        self.beside.values().flatten().any(|(each, _)| each == address)
    }

    /// Where each goes, from a layout with each note in its column one under another.
    pub(crate) fn place(&self, measured: &Measured) -> Placement {
        let bounds = |address: &Address| measured.boxes.get(address).copied();
        let mut placement =
            Placement { tops: HashMap::new(), columns: HashMap::new(), lines: Vec::new(), extent: Size::default() };
        for (holder, notes) in &self.beside {
            let Some(column) = bounds(&holder.then(Step::Notes)) else { continue };
            let mut placed: Vec<(&Address, Bounds<Pixels>, Bounds<Pixels>)> = notes
                .iter()
                .filter_map(|(note, _)| {
                    let target = self.target(note)?;
                    Some((note, bounds(target)?, bounds(note)?))
                })
                .collect();
            placed.sort_by(|a, b| f32::from(a.1.center().y).total_cmp(&f32::from(b.1.center().y)));
            let mut below = column.top();
            for (note, target, drawn) in placed {
                let top = (target.center().y - drawn.size.height / 2.0).max(below);
                placement.tops.insert(note.clone(), top - column.top());
                below = top + drawn.size.height + APART;
            }
            placement.columns.insert(holder.clone(), (below - APART - column.top()).max(px(0.0)));
        }
        for (note, on) in &self.notes {
            if let (Some(drawn), Some(target)) = (bounds(note), bounds(on)) {
                placement.lines.extend(line(drawn, target).map(|(dot, segments)| Line {
                    note: note.clone(),
                    on: on.clone(),
                    dot,
                    segments,
                }));
            }
        }
        let far = measured
            .boxes
            .values()
            .fold(point(px(0.0), px(0.0)), |far, each| point(far.x.max(each.right()), far.y.max(each.bottom())));
        let margin = look::Space::XXLarge.size();
        placement.extent = Size { width: far.x + margin, height: far.y + margin };
        placement
    }

    fn target(&self, note: &Address) -> Option<&Address> {
        self.notes.iter().find(|(each, _)| each == note).map(|(_, on)| on)
    }
}

type Segments = Vec<(Point<Pixels>, Point<Pixels>)>;

/// From the side of `target` that faces the note to the note's nearest side, or none for a note over what it's pinned
/// to, such as one in a column inside the section it's pinned to.
fn line(note: Bounds<Pixels>, target: Bounds<Pixels>) -> Option<(Point<Pixels>, Segments)> {
    let across = |from: Pixels, to: Pixels, y: Pixels, note_y: Pixels| {
        let dot = point(from, y);
        let end = point(to, note_y);
        (dot, bent(dot, end, true))
    };
    let down = |from: Pixels, to: Pixels, x: Pixels, note_x: Pixels| {
        let dot = point(x, from);
        let end = point(note_x, to);
        (dot, bent(dot, end, false))
    };
    let level = |a: Bounds<Pixels>, b: Bounds<Pixels>| within(b.center().y, a.top(), a.bottom());
    let plumb = |a: Bounds<Pixels>, b: Bounds<Pixels>| within(b.center().x, a.left(), a.right());
    if note.left() >= target.right() {
        let y = level(target, note);
        Some(across(target.right(), note.left(), y, within(y, note.top(), note.bottom())))
    } else if note.right() <= target.left() {
        let y = level(target, note);
        Some(across(target.left(), note.right(), y, within(y, note.top(), note.bottom())))
    } else if note.top() >= target.bottom() {
        let x = plumb(target, note);
        Some(down(target.bottom(), note.top(), x, within(x, note.left(), note.right())))
    } else if note.bottom() <= target.top() {
        let x = plumb(target, note);
        Some(down(target.top(), note.bottom(), x, within(x, note.left(), note.right())))
    } else {
        None
    }
}

/// `value` kept `INSET` inside `low` to `high`, or their middle where they're too close for that.
fn within(value: Pixels, low: Pixels, high: Pixels) -> Pixels {
    if high - low <= INSET * 2.0 { (low + high) / 2.0 } else { value.clamp(low + INSET, high - INSET) }
}

/// Straight where its ends are level, and otherwise turning halfway.
fn bent(from: Point<Pixels>, to: Point<Pixels>, across: bool) -> Segments {
    if across {
        if (from.y - to.y).abs() < px(0.5) {
            return vec![(from, point(to.x, from.y))];
        }
        let turn = from.x + (to.x - from.x) / 2.0;
        vec![(from, point(turn, from.y)), (point(turn, from.y), point(turn, to.y)), (point(turn, to.y), to)]
    } else {
        if (from.x - to.x).abs() < px(0.5) {
            return vec![(from, point(from.x, to.y))];
        }
        let turn = from.y + (to.y - from.y) / 2.0;
        vec![(from, point(from.x, turn)), (point(from.x, turn), point(to.x, turn)), (point(to.x, turn), to)]
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::size;

    use super::*;

    fn at(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    #[test]
    fn a_line_runs_from_the_side_that_faces_the_note() {
        let target = at(0.0, 0.0, 100.0, 40.0);

        let (dot, segments) = line(at(140.0, 0.0, 80.0, 40.0), target).unwrap();
        assert_eq!((dot, segments.len()), (point(px(100.0), px(20.0)), 1));

        let (dot, _) = line(at(0.0, 80.0, 80.0, 40.0), target).unwrap();
        assert_eq!(dot.y, px(40.0));

        assert!(line(at(10.0, 10.0, 20.0, 20.0), target).is_none(), "a note over what it's pinned to has no line");
    }
}
