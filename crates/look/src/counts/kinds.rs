use gpui_kit::Hsla;

use crate::colors::Colors;
use crate::named::named;

named! {
    /// What a count counts, which its colour and weight follow.
    CountKind {
        /// How many need a look, such as a collapsed project's workspaces.
        NeedsALook,
        /// Only how many there are, such as the files Changes lists.
        HowMany,
    }
}

impl CountKind {
    /// Its colour, and whether it's stronger than the text around it.
    pub(super) fn drawn(self, colors: &Colors) -> (Hsla, bool) {
        match self {
            CountKind::NeedsALook => (colors.text, true),
            CountKind::HowMany => (colors.text_muted, false),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}

named! {
    /// Whose lines added and removed they are, which their weight follows.
    LinesKind {
        /// A file's, or a change's of a few files, read beside it, such as a changed file's row.
        Plain,
        /// A workspace's in all, glanced at down a list of names, such as the sidebar's rows.
        Workspace,
    }
}

impl LinesKind {
    pub(super) fn stronger(self) -> bool {
        match self {
            LinesKind::Plain => false,
            LinesKind::Workspace => true,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 1] {
        [format!("{self:?}")]
    }
}
