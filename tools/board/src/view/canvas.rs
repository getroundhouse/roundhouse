//! The board's kinds of text and spacing, for what lays out and explains a board. They're larger than the app's,
//! since a board is read zoomed out, and a section's name has to stand apart from the rules under it. What a board
//! shows of the app keeps `look`'s.

use gpui_kit::{FontWeight, Styled, Window, px, relative};
use look::{Type, Typeset as _};

pub(crate) use crate::model::Canvas;

/// Round the whole board.
pub(super) const MARGIN: f32 = 64.0;
/// Between one section and the next.
pub(super) const SECTION_GAP: f32 = 96.0;
/// Between sections side by side, each named over what it holds.
pub(super) const COLUMN_GAP: f32 = 2.0 * SECTION_GAP;
/// The widest the board's sentences run, in its own text.
pub(super) const MEASURE: f32 = 760.0;

pub(super) trait OnCanvas: Styled + Sized {
    /// Set as the board sets its own parts, in the window's font.
    #[must_use]
    fn canvas(self, kind: Canvas, window: &Window) -> Self {
        let (size, line, weight) = match kind {
            Canvas::Title => (48.0, 1.15, FontWeight::MEDIUM),
            Canvas::Section => (34.0, 1.2, FontWeight::MEDIUM),
            Canvas::Part => (22.0, 1.3, FontWeight::MEDIUM),
            Canvas::Headline => (17.0, 1.4, FontWeight::MEDIUM),
            Canvas::Prose => (16.0, 1.55, FontWeight::NORMAL),
            Canvas::Label => (14.0, 1.4, FontWeight::NORMAL),
        };
        // `look` sets nothing the board's own kinds don't set again, but the font is the window's.
        self.typeset(Type::Body, window).text_size(px(size)).line_height(relative(line)).font_weight(weight)
    }
}

impl<S: Styled> OnCanvas for S {}
