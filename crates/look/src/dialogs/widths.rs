use gpui_kit::{Pixels, px};

use crate::named::named;

named! {
    /// How wide a dialog is, by how much it holds.
    DialogWidth {
        /// A question and its answers, such as closing a chat whose agent is working.
        Small,
        /// A field, a line or two and its answers, such as renaming a chat.
        Regular,
        /// What a line of its own runs across, or three answers.
        Wide,
    }
}

impl DialogWidth {
    /// How wide a dialog is, unless the window is narrower.
    pub fn width(self) -> Pixels {
        match self {
            DialogWidth::Small => px(360.),
            DialogWidth::Regular => px(448.),
            DialogWidth::Wide => px(512.),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        [format!("{self:?}"), format!("{}px", f32::from(self.width()))]
    }
}
