use gpui_kit::{Hsla, Pixels, px};

use crate::colors::Colors;
use crate::dimensions::Reach;
use crate::named::named;

named! {
    /// Why a pane is empty, which says the colour of the mark over what it says.
    EmptyKind {
        /// Nothing's there yet, such as before there's a project or a workspace.
        Missing,
        /// What the pane is for can't be shown, such as with no hub.
        Failed,
    }
}

/// How wide the mark is, larger on a handheld by as much as the text under it is.
pub(super) const fn mark_width(reach: Reach) -> Pixels {
    match reach {
        Reach::Desk => px(72.0),
        Reach::Handheld => px(87.0),
    }
}

/// How wide what it says may run before it wraps, wider on a handheld by as much as its text is, so a line holds as
/// many words. On a phone that's wider than the screen, so it wraps at the screen.
pub(super) const fn says_width(reach: Reach) -> Pixels {
    match reach {
        Reach::Desk => px(400.0),
        Reach::Handheld => px(486.0),
    }
}

impl EmptyKind {
    pub(super) fn mark(self, colors: &Colors) -> Hsla {
        match self {
            EmptyKind::Missing => colors.brand,
            EmptyKind::Failed => colors.error,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        let mark = match self {
            EmptyKind::Missing => "brand",
            EmptyKind::Failed => "error",
        };
        [format!("{self:?}"), mark.to_string()]
    }
}
