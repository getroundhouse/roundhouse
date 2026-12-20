use gpui_kit::{Pixels, Styled, px};

use crate::named::named;

/// The width of every edge, and of a line between two things.
pub const EDGE: Pixels = px(1.0);
/// A rule that stands for an edge on that side only, so it's wider than one.
pub const QUOTE_RULE: Pixels = px(2.0);
pub const TAB_LINE: Pixels = px(2.0);

named! {
    /// A corner, by what it's on.
    Corner {
        /// Something to use, such as a button or a field, and what's set small beside them, such as a chip.
        Control,
        /// A card, and what the app draws over the rest, such as a menu or a dialog.
        Card,
        /// A control about as tall as a line of text, such as a question's checkbox.
        InlineControl,
        /// What's drawn a few pixels across, such as the square in Stop.
        Glyph,
        /// A block of a rendered diff that changed, at its end, since a quote's rule is at its start.
        ChangedBlock,
    }
}

impl Corner {
    pub const fn radius(self) -> Pixels {
        match self {
            Corner::Control => px(6.0),
            Corner::Card => px(10.0),
            Corner::InlineControl | Corner::ChangedBlock => px(4.0),
            Corner::Glyph => px(2.0),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        [format!("{self:?}"), format!("{}px", f32::from(self.radius()))]
    }
}

pub trait Shaped: Styled + Sized {
    #[must_use]
    fn corners(self, corner: Corner) -> Self {
        self.rounded(corner.radius())
    }

    /// Rounds its top corners, for something that sits on what's below it, as the queue does on the composer, so the
    /// two read as one.
    #[must_use]
    fn corners_top(self, corner: Corner) -> Self {
        self.rounded_t(corner.radius())
    }
}

impl<E: Styled> Shaped for E {}
