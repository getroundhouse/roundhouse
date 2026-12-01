//! A row that hasn't changed is the same `Arc` as in the frame before, so a view can tell.

use std::sync::Arc;

use protocol::terminal::TerminalSize;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub size: TerminalSize,
    pub rows: Vec<Arc<Row>>,
    /// `None` while it's hidden or scrolled out of sight.
    pub cursor: Option<Cursor>,
    /// The colours of a cell that sets none.
    pub foreground: Rgb,
    pub background: Rgb,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// Only the stretches whose background isn't the terminal's, in order.
    pub backgrounds: Vec<Background>,
    /// Leaves out a blank cell with no line through or under it.
    pub glyphs: Vec<Glyph>,
    pub selected: Option<Selected>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    pub col: u16,
    pub cells: u16,
}

impl Row {
    /// The row's text, with a space for each cell that draws nothing before the last that does.
    #[must_use]
    pub fn text(&self) -> String {
        let mut text = String::new();
        let mut next = 0;
        for glyph in &self.glyphs {
            text.extend(std::iter::repeat_n(' ', usize::from(glyph.col.saturating_sub(next))));
            match &glyph.text {
                GlyphText::Char(one) => text.push(*one),
                GlyphText::Cluster(cluster) => text.push_str(cluster),
            }
            next = glyph.col + if glyph.wide { 2 } else { 1 };
        }
        text
    }

    pub(crate) fn wide_at(&self, col: u16) -> bool {
        self.glyphs.binary_search_by_key(&col, |glyph| glyph.col).is_ok_and(|at| self.glyphs[at].wide)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Background {
    pub col: u16,
    pub cells: u16,
    pub color: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub col: u16,
    pub text: GlyphText,
    pub color: Rgb,
    pub look: Look,
    pub wide: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GlyphText {
    Char(char),
    Cluster(Box<str>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[expect(clippy::struct_excessive_bools, reason = "each is a style of its own, which a program sets or leaves off")]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub col: u16,
    pub row: u16,
    pub shape: CursorShape,
    /// `None` unless the program set one.
    pub color: Option<Rgb>,
    /// Whether it's over either cell of a wide character, so it covers both, and `col` is the first.
    pub wide: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// As `0xRRGGBB`.
    #[must_use]
    pub fn hex(self) -> u32 {
        (u32::from(self.r) << 16) | (u32::from(self.g) << 8) | u32::from(self.b)
    }
}
