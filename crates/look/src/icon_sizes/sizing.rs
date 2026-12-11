use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::{Pixels, Window, px};

use crate::dimensions::Reach;
use crate::named::named;

named! {
    /// How big an icon is, as wide as it's tall. One set among text is as big as the text at the app's own scale.
    IconSize {
        /// Among a detail's or code's text, and beside a small button's words.
        Small,
        /// Among body text, and beside a regular button's words.
        Regular,
        /// Standing for what a row, a tab, a bar, a card or a call's line is, at its start, and beside a large button's
        /// words.
        Large,
    }
}

impl IconSize {
    pub fn size(self, window: &Window) -> Pixels {
        self.size_at(Reach::of(window))
    }

    pub(crate) const fn size_at(self, reach: Reach) -> Pixels {
        match reach {
            Reach::Desk => match self {
                IconSize::Small => px(12.0),
                IconSize::Regular => px(14.0),
                IconSize::Large => px(16.0),
            },
            Reach::Handheld => match self {
                IconSize::Small => px(15.0),
                IconSize::Regular => px(17.0),
                IconSize::Large => px(22.0),
            },
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 3] {
        let pixels = |reach| format!("{}px", f32::from(self.size_at(reach)));
        [format!("{self:?}"), pixels(Reach::Desk), pixels(Reach::Handheld)]
    }
}

/// Sizes an icon by one of `look`'s sizes, rather than as one of the kit's or as the text around it.
pub trait IconSizing {
    /// A button that's given it as its icon sizes it again, by its own size.
    #[must_use]
    fn sized(self, size: IconSize, window: &Window) -> Self;
}

impl IconSizing for Icon {
    fn sized(self, size: IconSize, window: &Window) -> Self {
        self.with_size(size.size(window))
    }
}
