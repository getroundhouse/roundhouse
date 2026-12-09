use gpui_kit::{Hsla, Pixels, px};

use crate::colors::Colors;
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

/// With five rows of dots.
pub(super) const MARK: Pixels = px(72.0);
/// How wide what it says may run before it wraps.
pub(super) const SAYS: Pixels = px(400.0);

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
