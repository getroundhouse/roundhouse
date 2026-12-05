use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::App;
use gpui_kit::base::input::{Spacer, SpacerProvider};

use super::{At, Feed, Height, Rows};

/// How many lines tall each row the host draws at its content's height is, by its key, as it was last measured.
#[derive(Debug, Default)]
pub(crate) struct Heights(HashMap<u64, usize>);

impl Heights {
    /// Whether it's another height than it was.
    pub(crate) fn set(&mut self, key: u64, lines: usize) -> bool {
        self.0.insert(key, lines) != Some(lines)
    }

    /// One line until it's measured, so it shows where it will be.
    fn of(&self, key: u64) -> usize {
        self.0.get(&key).copied().unwrap_or(1)
    }
}

/// The editor's blank rows for the rows between lines, each the host draws named by its key, and `room` rows above the
/// first line, which a find bar covers.
pub(crate) struct Spacers {
    pub(crate) feed: Rc<Feed>,
    pub(crate) heights: Rc<RefCell<Heights>>,
    pub(crate) room: usize,
}

impl SpacerProvider for Spacers {
    fn spacers(&self, lines: Range<usize>, cx: &App) -> Vec<Spacer> {
        let heights = self.heights.borrow();
        let filled = look::Strength::Strong.of(look::colors(cx).inset);
        let spacer = |at: At, rows: usize| match at {
            At::Above(line) => Spacer::above(line, rows),
            At::Below(line) => Spacer::below(line, rows),
        };
        let line = |at: At| match at {
            At::Above(line) | At::Below(line) => line,
        };
        let between = self.feed.between.iter().filter(|between| lines.contains(&line(between.at)));
        let spacers = between.map(|between| match between.rows {
            Rows::Drawn { key, height: Height::Lines(rows) } => spacer(between.at, rows).with_key(key),
            Rows::Drawn { key, height: Height::Content } => spacer(between.at, heights.of(key)).with_key(key),
            Rows::Filler(rows) => spacer(between.at, rows).with_background(filled),
        });
        let room = (self.room > 0 && lines.contains(&0)).then(|| Spacer::above(0, self.room));
        room.into_iter().chain(spacers).collect()
    }
}
