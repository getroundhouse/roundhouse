use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::{Pixels, StyleRefinement, Styled as _};

use crate::ControlSize;
use crate::typography::Typeset as _;

/// The kit's size for `size`, for what the kit still sizes from it: the room between its icon and its words, and the
/// caret after the words of one that opens a menu.
const fn kit(size: ControlSize) -> Size {
    match size {
        ControlSize::Small => Size::XSmall,
        ControlSize::Regular => Size::Small,
        ControlSize::Large => Size::Medium,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Shape {
    Words(ControlSize),
    Square(ControlSize),
}

impl Shape {
    pub(super) fn room(self) -> Pixels {
        match self {
            Shape::Words(size) => size.padding(),
            Shape::Square(size) => size.inset(),
        }
    }

    pub(super) fn sized(self, kit: Button) -> Button {
        match self {
            Shape::Words(size) => kit.sized(size),
            Shape::Square(size) => kit.sized_square(size),
        }
    }
}

/// How wide the one who made it asked for, in place of its shape's own width.
#[derive(Clone, Copy)]
pub(super) enum Width {
    Of(Pixels),
    Full,
}

pub trait Sizing {
    #[must_use]
    fn sized(self, size: ControlSize) -> Self;

    /// An icon that's the button's child keeps its own size, and is in the middle too.
    #[must_use]
    fn sized_square(self, size: ControlSize) -> Self;
}

impl Sizing for Button {
    fn sized(self, size: ControlSize) -> Self {
        let words = StyleRefinement::default().typeset(size.text());
        let icon = Size::Size(size.icon_with_words().size());
        self.with_size(kit(size)).content_style(words, icon).h(size.height()).px(size.padding())
    }

    fn sized_square(self, size: ControlSize) -> Self {
        let icon = Size::Size(size.icon().size());
        self.with_size(kit(size)).content_style(StyleRefinement::default(), icon).size(size.height()).p_0()
    }
}
