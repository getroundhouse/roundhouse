use gpui_kit::Hsla;

use crate::colors::{Colors, Strength};
use crate::named::named;

named! {
    /// What a badge's tone is, which its colours follow.
    BadgeKind {
        /// Something that's simply so, such as `Default` beside an account.
        Plain,
        /// Something to watch, such as a login that ends soon.
        Warning,
        /// Something that went wrong, such as how many times in a row a request to the model failed.
        Failure,
    }
}

impl BadgeKind {
    /// Its words' colour and its fill.
    pub(super) fn colors(self, colors: &Colors) -> (Hsla, Hsla) {
        match self {
            BadgeKind::Plain => (colors.text_muted, Strength::XSoft.of(colors.text)),
            BadgeKind::Warning => (colors.warning, Strength::Soft.of(colors.warning)),
            BadgeKind::Failure => (colors.stopped, Strength::Soft.of(colors.stopped)),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
