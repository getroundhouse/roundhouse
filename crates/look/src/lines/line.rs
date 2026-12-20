use gpui_kit::component::h_flex;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div};

use crate::colors::colors;
use crate::shape::EDGE;
use crate::space::Space;

pub(super) const AROUND_THE_MIDDLE: Space = Space::Medium;

pub fn line() -> Line {
    Line { down: false, middle: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct Line {
    down: bool,
    middle: Option<AnyElement>,
}

impl Line {
    pub fn down(mut self) -> Self {
        self.down = true;
        self
    }

    pub fn middle(mut self, middle: impl IntoElement) -> Self {
        self.middle = Some(middle.into_any_element());
        self
    }
}

impl RenderOnce for Line {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let edge = colors(cx).edge;
        match self.middle {
            None if self.down => div().flex_none().h_full().w(EDGE).bg(edge).into_any_element(),
            None => div().flex_none().w_full().h(EDGE).bg(edge).into_any_element(),
            Some(middle) => {
                let side = || div().flex_1().h(EDGE).bg(edge);
                h_flex()
                    .w_full()
                    .items_center()
                    .gap(AROUND_THE_MIDDLE)
                    .child(side())
                    .child(middle)
                    .child(side())
                    .into_any_element()
            }
        }
    }
}
