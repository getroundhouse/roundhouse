use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{EditorState, Spacer, SpacerProvider};
use gpui_kit::{App, WeakEntity};

use super::level::{Blank, Wrapped, levelled, unlevelled};
use super::marks::colour_of_tint;
use super::{At, Feed, Rows, Tint};

/// How many lines tall each row the host draws at its content's height is, by its key, as it was last measured.
#[derive(Debug, Default)]
pub(crate) struct Heights(HashMap<u64, usize>);

impl Heights {
    /// Whether it's another height than it was.
    pub(crate) fn set(&mut self, key: u64, lines: usize) -> bool {
        self.0.insert(key, lines) != Some(lines)
    }

    /// One line until it's measured, so it shows where it will be.
    pub(super) fn of(&self, key: u64) -> usize {
        self.0.get(&key).copied().unwrap_or(1)
    }
}

/// The editor's blank rows for the rows between lines, each the host draws named by its key, and `room` rows above the
/// first line, which a find bar covers.
pub(crate) struct Spacers {
    pub(crate) feed: Rc<Feed>,
    pub(crate) heights: Rc<RefCell<Heights>>,
    pub(crate) room: usize,
    /// The side its lines are kept level with, where long lines wrap.
    pub(crate) beside: Option<Beside>,
}

/// Two editors side by side, as one's blank rows are worked out. Each editor owns its blank rows, so they hold
/// neither editor.
pub(crate) struct Beside {
    pub(crate) own: WeakEntity<EditorState>,
    pub(crate) other: WeakEntity<EditorState>,
    pub(crate) feed: Rc<Feed>,
}

impl Spacers {
    /// Its blank rows, level with the lines beside it where it has a side to be level with.
    fn blanks(&self, heights: &Heights, cx: &App) -> Vec<Blank> {
        let sides =
            self.beside.as_ref().and_then(|beside| Some((beside, beside.own.upgrade()?, beside.other.upgrade()?)));
        let Some((beside, own, other)) = sides else { return unlevelled(&self.feed, heights) };
        let (own, other) = (own.read(cx).display_map(), other.read(cx).display_map());
        let own_rows = |line: usize| own.visible_wrap_row_count_for_buffer_line(line);
        let other_rows = |line: usize| other.visible_wrap_row_count_for_buffer_line(line);
        levelled(
            &Wrapped { feed: &self.feed, lines: own.buffer_line_count(), rows: &own_rows },
            &Wrapped { feed: &beside.feed, lines: other.buffer_line_count(), rows: &other_rows },
            heights,
        )
    }
}

impl SpacerProvider for Spacers {
    fn spacers(&self, lines: Range<usize>, cx: &App) -> Vec<Spacer> {
        let heights = self.heights.borrow();
        let filled = colour_of_tint(Tint::Filler, cx);
        let spacer = |blank: Blank| match blank {
            Blank::Between { ix, rows } => {
                let between = &self.feed.between[ix];
                let spacer = match between.at {
                    At::Above(line) => Spacer::above(line, rows),
                    At::Below(line) => Spacer::below(line, rows),
                };
                match between.rows {
                    Rows::Drawn { key, .. } => spacer.with_key(key),
                    Rows::Filler(_) => spacer.with_background(filled),
                }
            }
            // In the line's tint, so a line of a taller pair is one band.
            Blank::Under { line, rows } => {
                let tints = &self.feed.tints;
                let tint = tints.binary_search_by_key(&line, |(line, _)| *line).ok().map(|ix| tints[ix].1);
                let spacer = Spacer::below(line, rows);
                match tint {
                    Some(tint) => spacer.with_background(colour_of_tint(tint, cx)),
                    None => spacer,
                }
            }
        };
        let spacers = self.blanks(&heights, cx).into_iter().map(spacer).filter(|spacer| lines.contains(&spacer.line()));
        let room = (self.room > 0 && lines.contains(&0)).then(|| Spacer::above(0, self.room));
        room.into_iter().chain(spacers).collect()
    }
}
