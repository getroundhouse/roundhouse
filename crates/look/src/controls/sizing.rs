use gpui_kit::component::button::Button;
use gpui_kit::component::{Sizable as _, Size};
use gpui_kit::{Pixels, StyleRefinement, Styled as _, Window};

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
    pub(super) fn room(self, window: &Window) -> Pixels {
        match self {
            Shape::Words(size) => size.padding(),
            Shape::Square(size) => size.inset(window),
        }
    }

    /// The square of its size, for one that shows only its icon.
    pub(super) fn square(self) -> Shape {
        match self {
            Shape::Words(size) | Shape::Square(size) => Shape::Square(size),
        }
    }

    pub(super) fn sized(self, kit: Button, window: &Window) -> Button {
        match self {
            Shape::Words(size) => kit.sized(size, window),
            Shape::Square(size) => kit.sized_square(size, window),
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
    fn sized(self, size: ControlSize, window: &Window) -> Self;

    /// An icon that's the button's child keeps its own size, and is in the middle too.
    #[must_use]
    fn sized_square(self, size: ControlSize, window: &Window) -> Self;
}

impl Sizing for Button {
    fn sized(self, size: ControlSize, window: &Window) -> Self {
        let words = StyleRefinement::default().typeset(size.text(), window);
        let icon = Size::Size(size.icon_with_words().size(window));
        self.with_size(kit(size)).content_style(words, icon).h(size.height(window)).px(size.padding())
    }

    fn sized_square(self, size: ControlSize, window: &Window) -> Self {
        let icon = Size::Size(size.icon().size(window));
        self.with_size(kit(size)).content_style(StyleRefinement::default(), icon).size(size.height(window)).p_0()
    }
}
