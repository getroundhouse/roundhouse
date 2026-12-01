use gpui_kit::{Pixels, px};

use crate::named::named;

named! {
    /// How wide a tab is.
    TabWidth {
        /// Every tab in the bar the same width, so the row doesn't shift when one gets its name.
        Even,
        /// As wide as its name, for a few tabs whose names don't change.
        Fits,
    }
}

impl TabWidth {
    /// `None` for one with no width of its own.
    pub fn width(self) -> Option<Pixels> {
        match self {
            TabWidth::Even => Some(px(200.)),
            TabWidth::Fits => None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        let width = self.width().map_or_else(|| "Its name's".to_string(), |width| format!("{}px", f32::from(width)));
        [format!("{self:?}"), width]
    }
}
