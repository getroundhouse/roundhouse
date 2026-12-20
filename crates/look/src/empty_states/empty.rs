use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    TestSupportExt as _, Window, div,
};

use super::EmptyKind;
use super::kinds::{mark_width, says_width};
use crate::colors::colors;
use crate::controls::Button;
use crate::dimensions::Reach;
use crate::mark::still;
use crate::space::Space;
use crate::typography::{Type, Typeset as _};

pub fn empty(kind: EmptyKind, heading: impl Into<SharedString>) -> Empty {
    Empty { kind, heading: heading.into(), says: Vec::new(), answers: Vec::new(), id: None }
}

#[derive(IntoElement)]
#[must_use]
pub struct Empty {
    kind: EmptyKind,
    heading: SharedString,
    says: Vec<SharedString>,
    answers: Vec<Button>,
    id: Option<ElementId>,
}

impl Empty {
    /// Each call adds a paragraph.
    pub fn says(mut self, words: impl Into<SharedString>) -> Self {
        self.says.push(words.into());
        self
    }

    /// Such as the main action, last.
    pub fn answer(mut self, button: Button) -> Self {
        self.answers.push(button);
        self
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
}

impl RenderOnce for Empty {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = colors(cx);
        let reach = Reach::of(window);
        let said = |words: SharedString| {
            div()
                .max_w(says_width(reach))
                .text_center()
                .typeset(Type::Body, window)
                .text_color(colors.text_muted)
                .child(words)
        };
        let drawn = v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap(Space::Large)
            .child(still(mark_width(reach), self.kind.mark(colors)))
            .child(
                v_flex()
                    .items_center()
                    .gap(Space::Small)
                    .child(div().typeset(Type::Heading, window).text_color(colors.text).child(self.heading))
                    .children(self.says.into_iter().map(said)),
            )
            .child(h_flex().gap(Space::Small).children(self.answers));
        match self.id {
            Some(id) => drawn.id(id).test_support().into_any_element(),
            None => drawn.into_any_element(),
        }
    }
}
