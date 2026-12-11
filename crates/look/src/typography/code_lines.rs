use gpui_kit::{Pixels, Window, px};

use crate::dimensions::Reach;
use crate::named::named;

named! {
    /// How far apart lines of code are, by where they're read. The terminal lays out its own grid.
    CodeLines {
        /// Read line by line, such as a file or a diff.
        File,
        /// Glanced at among the chat's prose, such as a code block in a reply.
        Chat,
    }
}

impl CodeLines {
    pub fn height(self, window: &Window) -> Pixels {
        self.height_at(Reach::of(window))
    }

    /// On a handheld, code among the chat's prose is on the lines iOS sets its own text on at code's size, and code
    /// read line by line is 3px further apart than that.
    pub(crate) fn height_at(self, reach: Reach) -> Pixels {
        match (reach, self) {
            (Reach::Desk, CodeLines::File) => px(20.0),
            (Reach::Desk, CodeLines::Chat) => px(17.0),
            (Reach::Handheld, CodeLines::File) => px(22.0),
            (Reach::Handheld, CodeLines::Chat) => px(19.0),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        let height = |reach| format!("{}px", f32::from(self.height_at(reach)));
        [format!("{self:?}"), height(Reach::Desk), height(Reach::Handheld)]
    }
}
