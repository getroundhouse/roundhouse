use gpui_kit::{DefiniteLength, Length, Pixels, px};

use crate::named::named;

named! {
    /// A step of the room between and around things, on a 4px grid. A length set for something else, such as one that
    /// lines a thing up with the text beside it, isn't a space.
    Space {
        /// Between a name and what's said under it, or between the lines of one list.
        XSmall,
        /// Between an icon or a mark and its words.
        Small,
        /// Around what's in a card, and at the end of every bar.
        Medium,
        /// At the sides of the chat's column, and where what's in every bar starts.
        Large,
        /// Around what's in Agents' panel, and the least room between the two ends of a line laid out to its ends.
        XLarge,
        /// At the sides of a Settings page, and between its lists.
        XXLarge,
    }
}

impl Space {
    pub const fn size(self) -> Pixels {
        match self {
            Space::XSmall => px(4.0),
            Space::Small => px(8.0),
            Space::Medium => px(12.0),
            Space::Large => px(16.0),
            Space::XLarge => px(24.0),
            Space::XXLarge => px(32.0),
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        [format!("{self:?}"), format!("{}px", f32::from(self.size()))]
    }
}

impl From<Space> for DefiniteLength {
    fn from(space: Space) -> Self {
        space.size().into()
    }
}

impl From<Space> for Length {
    fn from(space: Space) -> Self {
        space.size().into()
    }
}
