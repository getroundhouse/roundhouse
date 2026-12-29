//! An explanation opened from a warning in a row.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{Button, IconSize, IconSizing as _, Space, Type, Typeset as _};

pub(crate) fn warning(window: &Window, cx: &App) -> Icon {
    Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(look::colors(cx).warning)
}

#[derive(IntoElement)]
pub(crate) struct Recovery {
    pub(crate) id: &'static str,
    pub(crate) reason: SharedString,
    pub(crate) advice: SharedString,
    pub(crate) dismiss: Button,
    pub(crate) action: Button,
}

impl RenderOnce for Recovery {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let heading = h_flex()
            .gap(Space::Small)
            .child(warning(window, cx))
            .child(div().typeset(Type::Body, window).emphasis().child(self.reason));
        let advice = div()
            .id(self.id)
            .role(Role::Label)
            .aria_label(self.advice.clone())
            .max_h(px(160.0))
            .overflow_y_scroll()
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(self.advice)
            .test_support();
        let actions = h_flex().justify_end().gap(Space::Small).child(self.dismiss).child(self.action);
        let body = v_flex().gap(Space::Small).child(heading).child(advice).child(actions);
        look::over(cx).w(px(266.0)).p(Space::Medium).child(body)
    }
}
