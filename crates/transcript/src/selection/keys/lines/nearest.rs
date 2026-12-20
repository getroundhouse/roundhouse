use gpui_kit::{Bounds, Pixels, point, px, size};

use super::super::super::geometry::SAME_ROW;
use super::super::super::{Drawn, End, Geometry, Selecting, Selection};
use super::super::{Tried, Way, character_beside};
use crate::texts::{Leaves, TextKey};

#[derive(Clone, Debug, PartialEq)]
pub(in crate::selection::keys) struct Run {
    /// A move from anywhere else starts another run.
    pub(in crate::selection::keys) end: End,
    /// Where the end was when the first of them started.
    pub(super) across: Pixels,
    /// Whether the end is at the start of the row after where a row wraps, rather than at the end of the row before,
    /// which is where GPUI draws it.
    pub(super) wrapped: bool,
}

struct Start {
    caret: Bounds<Pixels>,
    across: Pixels,
    /// Whose neighbours beside it aren't above or below it.
    own: Option<Bounds<Pixels>>,
    /// All of which is laid out to go to.
    text: Option<TextKey>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Line {
    To(Run),
    /// With no line that way among the texts drawn, and where across the run keeps to, for once there's one.
    Past(Option<Run>),
    NotDrawn,
}

impl Selection {
    pub(in crate::selection::keys) fn line_beside(&self, end: &End, way: Way, past: bool) -> Tried {
        let selecting = self.inner.borrow();
        let run = selecting.keyed.run.as_ref().filter(|run| run.end == *end);
        let moved = move_a_line(&selecting.drawn, &|text| self.texts.leaves_of(text), end, run, way, past);
        drop(selecting);
        match moved {
            Line::To(run) => Tried::Moved(run.end.clone(), Some(run)),
            Line::Past(run) => {
                self.inner.borrow_mut().keyed.run = run;
                Tried::Past(way)
            }
            Line::NotDrawn => Tried::NotDrawn,
        }
    }

    /// The caret for `end` and the text it's drawn in, on the row a run left it on where a row wraps.
    pub(in crate::selection::keys) fn end_drawn<'a>(
        &self,
        selecting: &'a Selecting,
        end: &End,
    ) -> Option<(Bounds<Pixels>, &'a Drawn)> {
        let wrapped = selecting.keyed.run.as_ref().is_some_and(|run| run.end == *end && run.wrapped);
        let (caret, drawn, _) = drawn_at(&selecting.drawn, &|text| self.texts.leaves_of(text), end, wrapped)?;
        Some((caret, drawn))
    }
}

/// The end has to be drawn, but once the list has gone `past` it for this move, it's before every text drawn, and the
/// line is the first of them that way.
pub(super) fn move_a_line(
    drawn: &[Drawn],
    leaves: &dyn Fn(&TextKey) -> Option<Leaves>,
    end: &End,
    run: Option<&Run>,
    way: Way,
    past: bool,
) -> Line {
    let wrapped = run.is_some_and(|run| run.wrapped);
    let start = match drawn_at(drawn, leaves, end, wrapped) {
        Some((caret, _, geometry)) => {
            let own = geometry.blocks().into_iter().find(|block| holds(*block, caret));
            Start { caret, across: run.map_or(caret.left(), |run| run.across), own, text: Some(end.text.clone()) }
        }
        None if past => {
            let Some(caret) = before_every(drawn, way) else { return Line::Past(run.cloned()) };
            Start { caret, across: run.map_or(caret.left(), |run| run.across), own: None, text: None }
        }
        None => return Line::NotDrawn,
    };
    match nearest_line(drawn, leaves, &start, way) {
        Some((moved, wrapped)) => Line::To(Run { end: moved, across: start.across, wrapped }),
        None => Line::Past(Some(Run { end: end.clone(), across: start.across, wrapped })),
    }
}

/// The caret for `end`, with the text and the leaf it's drawn in, at the start of the row after where a row wraps if
/// it's `wrapped` there.
fn drawn_at<'a>(
    drawn: &'a [Drawn],
    leaves: &dyn Fn(&TextKey) -> Option<Leaves>,
    end: &End,
    wrapped: bool,
) -> Option<(Bounds<Pixels>, &'a Drawn, &'a Geometry)> {
    let text = drawn.iter().find(|drawn| drawn.text == end.text)?;
    let (_, geometry) = text.leaves.iter().find(|(leaf, _)| *leaf == end.leaf)?;
    let on_the_next_row = || caret_after_wrap(leaves(&end.text)?.leaf(end.leaf)?, geometry, end.byte);
    let caret = wrapped.then(on_the_next_row).flatten().unwrap_or_else(|| geometry.caret(end.byte));
    Some((caret, text, geometry))
}

/// The place nearest across on the row nearest that way, in the end's own text or what shows of another. Where two rows
/// are as near, as cells in a table's row are, the one across from it, or the nearest across to it.
fn nearest_line(
    drawn: &[Drawn],
    leaves: &dyn Fn(&TextKey) -> Option<Leaves>,
    from: &Start,
    way: Way,
) -> Option<(End, bool)> {
    let (caret, x) = (from.caret, from.across);
    // Every block of rows that way, with how far its nearest row that way is from the end's, how far it is across,
    // and the point on that row to find a place at.
    let mut rows = Vec::new();
    for text in drawn {
        let own = from.text.as_ref() == Some(&text.text);
        for (leaf, geometry) in &text.leaves {
            for block in geometry.blocks().into_iter().filter_map(|block| goes_to(block, own, text)) {
                if from.own.is_some_and(|own| beside(own, block)) {
                    continue;
                }
                let y = match way {
                    Way::Back if block.top() < caret.top() - SAME_ROW => {
                        (block.bottom().min(caret.top()) - px(1.0)).max(block.top())
                    }
                    Way::On if block.bottom() > caret.bottom() + SAME_ROW => {
                        (block.top().max(caret.bottom()) + px(1.0)).min(block.bottom() - SAME_ROW)
                    }
                    Way::Back | Way::On => continue,
                };
                let off = if x < block.left() {
                    block.left() - x
                } else if x > block.right() {
                    x - block.right()
                } else {
                    Pixels::ZERO
                };
                rows.push(((y - caret.center().y).abs(), off, y, text, *leaf, geometry));
            }
        }
    }
    let closest = rows.iter().map(|(far, ..)| *far).reduce(Pixels::min)?;
    // Within half a row of the nearest is as near, so a cell beside the one across from it, a little lower, isn't it.
    let as_near = rows.iter().filter(|(far, ..)| *far <= closest + caret.size.height / 2.0);
    let (_, _, y, text, leaf, geometry) = as_near.min_by(|a, b| a.1.as_f32().total_cmp(&b.1.as_f32()))?;
    let found = geometry.index_for_position(point(x, *y), geometry.bounds());
    let shown = leaves(&text.text);
    let (byte, wrapped) = (shown.as_ref().and_then(|shown| shown.leaf(*leaf)))
        .map_or((found, false), |shown| nearest_across(shown, geometry, found, *y, x));
    Some((End { text: text.text.clone(), leaf: *leaf, byte }, wrapped))
}

/// All of it in the end's `own` text, and what shows of it in another.
fn goes_to(block: Bounds<Pixels>, own: bool, text: &Drawn) -> Option<Bounds<Pixels>> {
    let block = if own { block } else { block.intersect(&text.bounds) };
    (block.size.height > Pixels::ZERO).then_some(block)
}

/// Above it going down and below it going up, a row as tall as the first of them has.
fn before_every(drawn: &[Drawn], way: Way) -> Option<Bounds<Pixels>> {
    let showing = drawn.iter().flat_map(|text| {
        let blocks =
            text.leaves.iter().flat_map(|(_, geometry)| geometry.blocks().into_iter().map(move |b| (b, geometry)));
        blocks.filter_map(move |(block, geometry)| Some((goes_to(block, false, text)?, geometry)))
    });
    let laid_out: Vec<(Bounds<Pixels>, &Geometry)> = showing.collect();
    let (first, row) = laid_out.first().map(|(block, geometry)| (*block, geometry.caret(0).size.height))?;
    let all = laid_out.iter().map(|(block, _)| *block).fold(first, |all, block| all.union(&block));
    let top = match way {
        Way::Back => all.bottom(),
        Way::On => all.top() - row,
    };
    Some(Bounds::new(point(all.left(), top), size(px(1.0), row)))
}

/// Partly as high up, as a cell beside another in a table's row is.
fn beside(own: Bounds<Pixels>, block: Bounds<Pixels>) -> bool {
    block != own && block.top() < own.bottom() && own.top() < block.bottom()
}

fn holds(bounds: Bounds<Pixels>, caret: Bounds<Pixels>) -> bool {
    bounds.top() <= caret.center().y && caret.center().y <= bounds.bottom()
}

/// GPUI puts a point anywhere on a row's last character past it, which a press goes by, as the kit does, but a move up
/// or down is to the place nearest where it was across.
fn nearest_across(text: &str, geometry: &Geometry, found: usize, y: Pixels, x: Pixels) -> (usize, bool) {
    let found = text.floor_char_boundary(found.min(text.len()));
    let on_the_row = |caret: &Bounds<Pixels>| caret.top() <= y && y < caret.bottom();
    let on = |place: usize| {
        let caret = geometry.caret(place);
        if on_the_row(&caret) {
            return Some((caret, false));
        }
        caret_after_wrap(text, geometry, place).filter(on_the_row).map(|caret| (caret, true))
    };
    let off = |caret: &Bounds<Pixels>| (caret.left() - x).abs().as_f32();
    [character_beside(text, found, Way::Back), Some(found), character_beside(text, found, Way::On)]
        .into_iter()
        .flatten()
        .filter_map(|place| on(place).map(|(caret, wrapped)| (place, caret, wrapped)))
        .min_by(|(_, a, _), (_, b, _)| off(a).total_cmp(&off(b)))
        .map_or((found, false), |(place, _, wrapped)| (place, wrapped))
}

/// A line break isn't where a row wraps, so the place before one is only at the end of its row.
fn caret_after_wrap(text: &str, geometry: &Geometry, place: usize) -> Option<Bounds<Pixels>> {
    let next = character_beside(text, place, Way::On).filter(|next| !text[place..*next].contains('\n'))?;
    geometry.caret_on_the_next_row(place, next)
}
