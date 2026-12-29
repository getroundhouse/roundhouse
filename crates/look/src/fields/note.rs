use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div};

use crate::{IconSize, IconSizing as _, Space, Type, Typeset as _, colors};

#[derive(IntoElement)]
pub enum FieldNote {
    /// Adds a next step to a short correction in the field.
    Guidance(SharedString),
    /// Explains what must change before the form can be submitted.
    Error(SharedString),
    /// The person can go ahead with this value.
    Warning(SharedString),
}

impl FieldNote {
    pub(super) fn words(&self) -> &str {
        match self {
            Self::Guidance(words) | Self::Error(words) | Self::Warning(words) => words,
        }
    }
}

impl RenderOnce for FieldNote {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = colors(cx);
        let text = div().min_w_0().typeset(Type::Detail, window);
        let (icon, ink, words) = match self {
            Self::Guidance(words) => return text.text_color(c.text_muted).child(words),
            Self::Error(words) => (IconName::CircleX, c.error, words),
            Self::Warning(words) => (IconName::TriangleAlert, c.warning, words),
        };
        let mark = Icon::new(icon).sized(IconSize::Small, window).text_color(ink);
        let line = Type::Detail.default_lines(window);
        h_flex()
            .items_start()
            .gap(Space::Small)
            .child(h_flex().flex_none().h(line).child(mark))
            .child(text.text_color(c.text).child(words))
    }
}
