use gpui_kit::Hsla;

use crate::colors::{Colors, Strength};
use crate::named::named;

named! {
    /// What a pill's value is, which its colours follow.
    PillKind {
        /// A value as it was written, such as a command.
        Plain,
        /// What went wrong, as it was said, such as a call's error under its line.
        Failure,
    }
}

impl PillKind {
    /// Its words' colour and its fill.
    pub(super) fn colors(self, colors: &Colors) -> (Hsla, Hsla) {
        match self {
            PillKind::Plain => (colors.text_muted, colors.raised),
            PillKind::Failure => (colors.error, Strength::XSoft.of(colors.error)),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
