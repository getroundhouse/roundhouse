use std::ops::Range;

use gpui_kit::base::text::editor_host::LeafGeometry;
use gpui_kit::{Bounds, Pixels, Point, point, px, size};

use super::Pieces;

/// GPUI can lay out two places on the same row a fraction of a pixel apart.
pub(super) const SAME_ROW: Pixels = px(0.5);

pub(crate) enum Geometry {
    Markdown(LeafGeometry),
    Plain(Pieces),
}

impl Geometry {
    pub(super) fn bounds(&self) -> Bounds<Pixels> {
        match self {
            Geometry::Markdown(leaf) => leaf.bounds(),
            Geometry::Plain(pieces) => pieces.bounds(),
        }
    }

    /// Plain text can have space between its pieces, so it shows only if a piece does, not just the space between two.
    pub(super) fn shows(&self, bounds: Bounds<Pixels>) -> bool {
        match self {
            Geometry::Markdown(leaf) => leaf.bounds().intersects(&bounds),
            Geometry::Plain(pieces) => pieces.shows(bounds),
        }
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Geometry::Markdown(leaf) => leaf.len(),
            Geometry::Plain(pieces) => pieces.len(),
        }
    }

    /// The bounds of a caret at `byte`: as tall as the row it's on, from the row's top, as a caret there would be.
    pub(super) fn caret(&self, byte: usize) -> Bounds<Pixels> {
        let (top, row) = match self {
            Geometry::Markdown(leaf) => (leaf.position_for_index(byte), leaf.line_height()),
            Geometry::Plain(pieces) => pieces.caret(byte),
        };
        Bounds::new(top, size(px(1.0), row))
    }

    /// If a row wraps there, the start of the next row, with the character after it ending at `next`. GPUI draws a
    /// place where a row wraps at the end of the row before.
    pub(super) fn caret_on_the_next_row(&self, byte: usize, next: usize) -> Option<Bounds<Pixels>> {
        let (here, after) = (self.caret(byte), self.caret(next));
        let wraps = after.top() >= here.bottom() - SAME_ROW;
        wraps.then(|| Bounds::new(point(self.bounds().left(), after.top()), here.size))
    }

    /// Whether what's drawn at `at` is one of `words`, rather than the nearest place between two being in them.
    pub(super) fn draws(&self, words: &Range<usize>, at: Point<Pixels>, shows: Bounds<Pixels>) -> bool {
        let near = self.index_for_position(at, shows);
        let caret = self.caret(near);
        let before = (caret.top()..caret.bottom()).contains(&at.y) && at.x < caret.left();
        if before { words.start < near && near <= words.end } else { words.contains(&near) }
    }

    /// The blocks its rows are in, with no space between the rows of each: the whole of a leaf of Markdown, and each
    /// piece of a plain text.
    pub(super) fn blocks(&self) -> Vec<Bounds<Pixels>> {
        match self {
            Geometry::Markdown(leaf) => vec![leaf.bounds()],
            Geometry::Plain(pieces) => pieces.blocks(),
        }
    }

    /// The place between two characters on the row across from `at` or the nearest row, within `shows`, for a leaf that
    /// [`Geometry::shows`] there. Plain text can have space between its pieces, where the row across is in the next
    /// piece, which a place is found in only if it shows.
    pub(super) fn index_for_position(&self, at: Point<Pixels>, shows: Bounds<Pixels>) -> usize {
        match self {
            Geometry::Markdown(leaf) => leaf.index_for_position(at),
            Geometry::Plain(pieces) => pieces.index_for_position(at, shows),
        }
    }
}
