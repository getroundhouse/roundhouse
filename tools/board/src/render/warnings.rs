//! What looks wrong in a board's layout once it's measured, such as words cut off, parts that overlap or a note's line
//! across another part, each with the element it's about.

use std::collections::HashMap;
use std::fmt;

use gpui_kit::{Bounds, Pixels, Point, px};

use super::laid::{Laid, measured_elements, points};
use crate::model::{Address, Board, Step};

/// Something that looks wrong in a board's layout. It reads as a sentence that starts with the element it's about, as
/// the outline names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// The element it's about, which the outline sets it under.
    pub(super) about: Address,
    of: String,
    /// What's wrong, to follow the element's name, such as `runs 47pt past the right of …`.
    pub(super) what: String,
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.of, self.what)
    }
}

/// Less than this apart, two edges are taken as touching.
const TOUCHING: f32 = 0.5;

/// An element's address, what it's called, and its box.
type Boxed<'a> = (&'a Address, &'a str, Bounds<Pixels>);

/// Every warning about an element that one of `within` is or holds, or about any element where there are none.
pub(super) fn warnings(board: &Board, laid: &Laid, within: &[Address]) -> Vec<Warning> {
    let all = measured_elements(board, laid);
    let within = |address: &Address| within.is_empty() || within.iter().any(|each| each.holds(address));
    let named: HashMap<&Address, &str> = all.iter().map(|(address, label, _)| (address, label.as_str())).collect();
    let boxed: Vec<Boxed<'_>> =
        all.iter().filter_map(|(address, label, bounds)| Some((address, label.as_str(), (*bounds)?))).collect();
    let mut found = past_what_holds_them(&boxed, &named, laid);
    found.extend(overlapping_parts(&boxed, laid));
    found.extend(lines_across(&boxed, &named, laid));
    found.retain(|warning| within(&warning.about));
    found
}

fn warning(about: &Address, of: &str, what: String) -> Warning {
    Warning { about: about.clone(), of: of.to_string(), what }
}

/// Each element past what holds it, or past the board, and words that don't fit their box.
fn past_what_holds_them(boxed: &[Boxed<'_>], named: &HashMap<&Address, &str>, laid: &Laid) -> Vec<Warning> {
    let mut found = Vec::new();
    for &(address, label, bounds) in boxed {
        let holder = std::iter::successors(address.parent(), Address::parent)
            .find_map(|parent| Some((named.get(&parent).copied()?, laid.bounds(&parent)?)));
        if let Some((holder, outer)) = holder
            && let Some(side) = past(bounds, outer)
        {
            found.push(warning(address, label, format!("runs {side} of {holder}, which holds it")));
        } else if let Some(side) = past(bounds, laid.drawn) {
            found.push(warning(address, label, format!("runs {side} of the board")));
        }
        if let Some(words) = laid.bounds(&address.then(Step::Words))
            && let Some(side) = past(words, bounds)
        {
            let what = format!("has words that don't fit its box, and run {side}, so they're cut off or overflow");
            found.push(warning(address, label, what));
        }
    }
    found
}

/// Each element over another beside it. A note in a column is drawn inside the part beside it, apart from the others.
fn overlapping_parts(boxed: &[Boxed<'_>], laid: &Laid) -> Vec<Warning> {
    let apart: Vec<&Boxed<'_>> = boxed.iter().filter(|(address, _, _)| !laid.pins.in_a_column(address)).collect();
    let mut found = Vec::new();
    for (index, &&(address, label, bounds)) in apart.iter().enumerate() {
        for &&(other, other_label, other_bounds) in &apart[index + 1..] {
            if address.parent() == other.parent() && overlapping(bounds, other_bounds) {
                found.push(warning(address, label, format!("overlaps {other_label}")));
            }
        }
    }
    found
}

/// Each note's line across another part, or across another note's line.
fn lines_across(boxed: &[Boxed<'_>], named: &HashMap<&Address, &str>, laid: &Laid) -> Vec<Warning> {
    let mut found = Vec::new();
    let lines = laid.lines();
    let note = |address: &Address| named.get(address).copied().unwrap_or("a note");
    for line in lines {
        for &(address, label, bounds) in boxed {
            let at_an_end = address.holds(&line.note)
                || address.holds(&line.on)
                || line.on.holds(address)
                || line.note.holds(address);
            if !at_an_end && line.segments.iter().any(|&(from, to)| crosses(from, to, bounds)) {
                let what = format!("has a line that crosses {label}. Write the note beside what it's pinned to");
                found.push(warning(&line.note, note(&line.note), what));
            }
        }
    }
    for (index, line) in lines.iter().enumerate() {
        for other in &lines[index + 1..] {
            if line.segments.iter().any(|&one| other.segments.iter().any(|&two| cut(one, two))) {
                let what = format!("has a line that crosses the line of {}", note(&other.note));
                found.push(warning(&line.note, note(&line.note), what));
            }
        }
    }
    found
}

/// Which side `inner` runs past `outer` on, and by how much, if it does.
fn past(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> Option<String> {
    let sides = [
        ("past the left", outer.left() - inner.left()),
        ("past the top", outer.top() - inner.top()),
        ("past the right", inner.right() - outer.right()),
        ("past the bottom", inner.bottom() - outer.bottom()),
    ];
    let (side, by) = sides.into_iter().max_by(|a, b| f32::from(a.1).total_cmp(&f32::from(b.1)))?;
    (f32::from(by) > TOUCHING).then(|| format!("{}pt {side}", points(by)))
}

fn overlapping(a: Bounds<Pixels>, b: Bounds<Pixels>) -> bool {
    let across = a.right().min(b.right()) - a.left().max(b.left());
    let down = a.bottom().min(b.bottom()) - a.top().max(b.top());
    f32::from(across) > TOUCHING && f32::from(down) > TOUCHING
}

/// Whether the line from `from` to `to`, across or down, passes through the inside of `bounds`.
fn crosses(from: Point<Pixels>, to: Point<Pixels>, bounds: Bounds<Pixels>) -> bool {
    let inside = |value: Pixels, low: Pixels, high: Pixels| value > low + px(TOUCHING) && value < high - px(TOUCHING);
    let reach = |a: Pixels, b: Pixels, low: Pixels, high: Pixels| f32::from(a.max(b).min(high) - a.min(b).max(low));
    if (from.y - to.y).abs() < px(TOUCHING) {
        inside(from.y, bounds.top(), bounds.bottom()) && reach(from.x, to.x, bounds.left(), bounds.right()) > TOUCHING
    } else {
        inside(from.x, bounds.left(), bounds.right()) && reach(from.y, to.y, bounds.top(), bounds.bottom()) > TOUCHING
    }
}

/// Whether two lines, each across or down, cut through each other, rather than meeting at an end.
fn cut(one: (Point<Pixels>, Point<Pixels>), two: (Point<Pixels>, Point<Pixels>)) -> bool {
    let level = |(from, to): (Point<Pixels>, Point<Pixels>)| (from.y - to.y).abs() < px(TOUCHING);
    let (across, down) = match (level(one), level(two)) {
        (true, false) => (one, two),
        (false, true) => (two, one),
        _ => return false,
    };
    let (left, right) = (across.0.x.min(across.1.x), across.0.x.max(across.1.x));
    let (top, bottom) = (down.0.y.min(down.1.y), down.0.y.max(down.1.y));
    let (x, y) = (down.0.x, across.0.y);
    x > left + px(TOUCHING) && x < right - px(TOUCHING) && y > top + px(TOUCHING) && y < bottom - px(TOUCHING)
}
