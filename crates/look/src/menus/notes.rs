use gpui_kit::Hsla;

use crate::colors::Colors;
use crate::named::named;

named! {
    /// What a note at a menu's row's end says, which its colour follows.
    NoteKind {
        /// Something to know about what the row names, such as a hub's address.
        Detail,
        /// How many need a look, such as the workspaces on another hub.
        Count,
        /// What went wrong, such as a hub that can't be reached.
        Failure,
    }
}

impl NoteKind {
    pub(super) fn color(self, colors: &Colors) -> Hsla {
        match self {
            NoteKind::Detail => colors.text_faint,
            NoteKind::Count => colors.text,
            NoteKind::Failure => colors.error,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
