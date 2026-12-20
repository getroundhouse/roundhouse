use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{EditorState, RopeExt as _};
use gpui_kit::{App, Entity};

/// A match: the editor it's in, by its place among those searched, and which of that editor's matches it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct At {
    pub(crate) side: usize,
    pub(crate) ix: usize,
}

/// Where a match is in the order they show in: its row, its editor, the one on the left first, and where in its text.
type Key = (usize, usize, usize);

/// The matches of the editors searched, in the order they show in, one editor or two side by side. Each is placed by
/// a search among its editor's matches, so stepping doesn't go through them all.
pub(crate) struct Matches<'a> {
    sides: Vec<(&'a EditorState, Rc<Vec<Range<usize>>>)>,
}

impl<'a> Matches<'a> {
    pub(crate) fn of(editors: &[Entity<EditorState>], cx: &'a App) -> Self {
        let sides = editors.iter().map(|editor| {
            let editor = editor.read(cx);
            (editor, editor.search_session().matcher.matched_ranges())
        });
        Self { sides: sides.collect() }
    }

    pub(crate) fn total(&self) -> usize {
        self.sides.iter().map(|(_, ranges)| ranges.len()).sum()
    }

    /// How many matches come before `at`.
    pub(crate) fn before(&self, at: At) -> usize {
        let key = self.key(at);
        (0..self.sides.len()).map(|side| self.first_from(side, |other| other >= key)).sum()
    }

    /// The first match at or below the top of the view, or round to the first.
    pub(crate) fn first_below_the_top(&self) -> Option<At> {
        let top = self.sides.first().map_or(0, |(editor, _)| top_row(editor));
        let from = (0..self.sides.len()).map(|side| At { side, ix: self.first_from(side, |key| key.0 >= top) });
        self.least(from).or_else(|| self.least((0..self.sides.len()).map(|side| At { side, ix: 0 })))
    }

    /// The match after `at`, or before it, round from the last to the first.
    pub(crate) fn step(&self, at: At, forward: bool) -> Option<At> {
        let key = self.key(at);
        let sides = 0..self.sides.len();
        if forward {
            let after = sides.clone().map(|side| At { side, ix: self.first_from(side, |other| other > key) });
            self.least(after).or_else(|| self.least(sides.map(|side| At { side, ix: 0 })))
        } else {
            let before = sides
                .clone()
                .filter_map(|side| Some(At { side, ix: self.first_from(side, |other| other >= key).checked_sub(1)? }));
            let last = |side: usize| Some(At { side, ix: self.sides[side].1.len().checked_sub(1)? });
            self.most(before).or_else(|| self.most(sides.filter_map(last)))
        }
    }

    /// The first match at or after `start` in `side`'s text, in the order they show in, or round to the first.
    pub(crate) fn from(&self, side: usize, start: usize) -> Option<At> {
        let key = (row_of(self.sides[side].0, start), side, start);
        let from = (0..self.sides.len()).map(|side| At { side, ix: self.first_from(side, |other| other >= key) });
        self.least(from).or_else(|| self.least((0..self.sides.len()).map(|side| At { side, ix: 0 })))
    }

    /// Where `at` starts in its side's text.
    pub(crate) fn start(&self, at: At) -> Option<usize> {
        Some(self.sides[at.side].1.get(at.ix)?.start)
    }

    fn key(&self, at: At) -> Key {
        let (editor, ranges) = &self.sides[at.side];
        let start = ranges.get(at.ix).map_or(usize::MAX, |range| range.start);
        (row_of(editor, start), at.side, start)
    }

    /// The first of `side`'s matches whose key `from` holds for, or one past its last.
    fn first_from(&self, side: usize, from: impl Fn(Key) -> bool) -> usize {
        let (editor, ranges) = &self.sides[side];
        ranges.partition_point(|range| !from((row_of(editor, range.start), side, range.start)))
    }

    fn least(&self, ats: impl Iterator<Item = At>) -> Option<At> {
        ats.filter(|at| at.ix < self.sides[at.side].1.len()).min_by_key(|at| self.key(*at))
    }

    fn most(&self, ats: impl Iterator<Item = At>) -> Option<At> {
        ats.max_by_key(|at| self.key(*at))
    }
}

fn row_of(editor: &EditorState, offset: usize) -> usize {
    let line = editor.text().offset_to_point(offset.min(editor.text().len())).row;
    editor.display_map().buffer_line_to_display_row(line)
}

/// The display row at the top of the view.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a row is far below `usize::MAX`")]
fn top_row(editor: &EditorState) -> usize {
    let Some(line_height) = editor.line_height() else { return 0 };
    (-editor.scroll_y_f64() / f64::from(f32::from(line_height))).floor().max(0.0) as usize
}

/// Where `offset` is once `edits`, in ascending order, are made: moved by those before it, or at the start of the one
/// it was in.
pub(crate) fn moved(offset: usize, edits: &[(Range<usize>, String)]) -> usize {
    let (mut added, mut removed) = (0, 0);
    for (range, new) in edits {
        if range.end <= offset {
            (added, removed) = (added + new.len(), removed + range.len());
        } else {
            return range.start.min(offset) + added - removed;
        }
    }
    offset + added - removed
}
