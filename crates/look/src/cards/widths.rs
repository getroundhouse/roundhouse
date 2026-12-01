use gpui_kit::{Pixels, px};

use crate::named::named;

named! {
    /// How wide a card is. One over the rest has a width of its own, since nothing around it sets one.
    CardWidth {
        /// For rows that are short and say the same each time, such as a turn's card.
        Content,
        /// A few lines, such as a hover card.
        Small,
        /// More, or what runs across a line of its own, such as the workspace's card.
        Regular,
        /// As wide as what it's set in, such as the chat's column.
        Fills,
    }
}

impl CardWidth {
    /// `None` for one with no width of its own.
    pub fn width(self) -> Option<Pixels> {
        match self {
            CardWidth::Small => Some(px(300.)),
            CardWidth::Regular => Some(px(380.)),
            CardWidth::Content | CardWidth::Fills => None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn written(self) -> [String; 2] {
        let width = match self {
            CardWidth::Content => "What it holds".to_string(),
            CardWidth::Fills => "What it's set in".to_string(),
            CardWidth::Small | CardWidth::Regular => {
                self.width().map_or_else(String::new, |width| format!("{}px", f32::from(width)))
            }
        };
        [format!("{self:?}"), width]
    }
}
