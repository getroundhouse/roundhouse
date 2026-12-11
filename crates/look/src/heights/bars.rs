use gpui_kit::{Pixels, Window, px};

use crate::dimensions::Reach;
use crate::named::named;

named! {
    /// How tall a bar is, with an edge under it, chosen by where it sits. What else is called a bar, such as the find
    /// bar or the composer's, isn't one of these.
    BarSize {
        /// Under a bar, saying more of what that one shows, such as what each side of an image's comparison is.
        Small,
        /// Along the top of a pane or a card. Every one is as tall, so the bars side by side across the window line up.
        Regular,
    }
}

impl BarSize {
    /// The edge under it included.
    pub fn height(self, window: &Window) -> Pixels {
        self.height_at(Reach::of(window))
    }

    pub(crate) const fn height_at(self, reach: Reach) -> Pixels {
        match reach {
            Reach::Desk => match self {
                BarSize::Small => px(32.0),
                BarSize::Regular => px(40.0),
            },
            Reach::Handheld => match self {
                BarSize::Small => px(40.0),
                BarSize::Regular => px(44.0),
            },
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        let pixels = |reach| format!("{}px", f32::from(self.height_at(reach)));
        [format!("{self:?}"), pixels(Reach::Desk), pixels(Reach::Handheld)]
    }
}
