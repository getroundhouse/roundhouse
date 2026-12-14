use gpui_kit::{
    AnyElement, IntoElement, ParentElement as _, Pixels, Point, Size, Styled, Window, anchored, div, point, px,
};
use look::Space;

const TOP_STRIP: look::BarSize = look::BarSize::Regular;

const MARGIN: Space = Space::Medium;
// Close enough to catch a corner without having to drag all the way to both edges.
const SNAP: Pixels = px(16.0);

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Position {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
    Free(Point<Pixels>),
}

impl Position {
    pub(super) fn place(self, card: impl IntoElement + Styled + 'static, window: &Window) -> AnyElement {
        let top = TOP_STRIP.height(window) + MARGIN.size();
        match self {
            Self::BottomRight => card.absolute().bottom(MARGIN).right(MARGIN),
            Self::BottomLeft => card.absolute().bottom(MARGIN).left(MARGIN),
            Self::TopRight => card.absolute().top(top).right(MARGIN),
            Self::TopLeft => card.absolute().top(top).left(MARGIN),
            Self::Free(origin) => {
                // Keep the margin inside what GPUI fits, even when pausing makes the card taller.
                let room = div().p(MARGIN).pt(top).child(card);
                return anchored().position(origin).snap_to_window().child(room).into_any_element();
            }
        }
        .into_any_element()
    }

    pub(super) fn dragged(at: Point<Pixels>, size: Size<Pixels>, window: &Window) -> Self {
        let margin = MARGIN.size();
        let first = point(margin, TOP_STRIP.height(window) + margin);
        let last = Point::from(window.viewport_size()) - Point::from(size) - point(margin, margin);
        let at = at.clamp(&first, &last.max(&first));
        let left = at.x <= first.x + SNAP;
        let right = at.x >= last.x - SNAP;
        let top = at.y <= first.y + SNAP;
        let bottom = at.y >= last.y - SNAP;
        if right && bottom {
            Self::BottomRight
        } else if left && bottom {
            Self::BottomLeft
        } else if right && top {
            Self::TopRight
        } else if left && top {
            Self::TopLeft
        } else {
            Self::Free(at - first)
        }
    }
}
