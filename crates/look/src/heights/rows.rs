use gpui_kit::{Pixels, Window, px};

use crate::dimensions::Reach;
use crate::named::named;

named! {
    /// How tall a row of a list is that's one line tall, chosen by what the list is, so the rows of the same kind of
    /// list are as tall.
    RowSize {
        /// Used sparingly: a long list to look down, such as a file in a tree, the heading over any list, and a line on
        /// its own.
        Small,
        /// Most lists, such as the places to go in a sidebar.
        Regular,
        /// A row of a table, such as Home's workspaces.
        Large,
    }
}

impl RowSize {
    /// With any line drawn under it, such as the one between a table's rows.
    pub fn height(self, window: &Window) -> Pixels {
        self.height_at(Reach::of(window))
    }

    pub(crate) const fn height_at(self, reach: Reach) -> Pixels {
        match reach {
            Reach::Desk => match self {
                RowSize::Small => px(28.0),
                RowSize::Regular => px(36.0),
                RowSize::Large => px(44.0),
            },
            Reach::Handheld => match self {
                RowSize::Small => px(36.0),
                RowSize::Regular => px(44.0),
                RowSize::Large => px(56.0),
            },
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        let pixels = |reach| format!("{}px", f32::from(self.height_at(reach)));
        [format!("{self:?}"), pixels(Reach::Desk), pixels(Reach::Handheld)]
    }
}
