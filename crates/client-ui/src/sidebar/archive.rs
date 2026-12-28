//! An archive can finish after the person has moved on to another workspace.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    App, ClickEvent, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div, px,
};
use look::{Button, ButtonKind, ControlSize, IconSize, IconSizing as _, Space, Type, Typeset as _};

pub fn archiving(window: &Window, cx: &App) -> impl IntoElement {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child("Archiving…")
}

fn warning(window: &Window, cx: &App) -> Icon {
    Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(look::colors(cx).warning)
}

/// Open the explanation without pressing the workspace row.
pub fn archive_warning(id: impl Into<ElementId>, name: &str, window: &Window, cx: &App) -> Button {
    look::glyph_button(id, ButtonKind::Borderless, ControlSize::Small, warning(window, cx))
        .accessibility_label(format!("Couldn’t archive {name}. Show details"))
        .keeps_its_press()
}

/// A confirmed failure where the person can safely try again.
#[must_use]
#[derive(IntoElement)]
pub struct ArchiveDetails {
    reason: SharedString,
    advice: SharedString,
    dismiss: Button,
    retry: Button,
}

pub fn archive_details(reason: impl Into<SharedString>, advice: impl Into<SharedString>) -> ArchiveDetails {
    ArchiveDetails {
        reason: reason.into(),
        advice: advice.into(),
        dismiss: look::button("dismiss", ButtonKind::Quiet, ControlSize::Small, "Dismiss"),
        retry: look::button("retry", ButtonKind::Outlined, ControlSize::Small, "Try again"),
    }
}

impl ArchiveDetails {
    pub fn on_dismiss(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.dismiss = self.dismiss.on_click(handler);
        self
    }

    pub fn retry_off(mut self, off: bool) -> Self {
        self.retry = self.retry.off(off);
        self
    }

    pub fn on_retry(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.retry = self.retry.on_click(handler);
        self
    }
}

impl RenderOnce for ArchiveDetails {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let heading = h_flex()
            .gap(Space::Small)
            .child(warning(window, cx))
            .child(div().typeset(Type::Body, window).emphasis().child(self.reason));
        let advice = div()
            .id("archive-reason")
            .role(Role::Label)
            .aria_label(self.advice.clone())
            .max_h(px(160.0))
            .overflow_y_scroll()
            .typeset(Type::Body, window)
            .text_color(look::colors(cx).text_muted)
            .child(self.advice)
            .test_support();
        let actions = h_flex().justify_end().gap(Space::Small).child(self.dismiss).child(self.retry);
        let body = v_flex().gap(Space::Small).child(heading).child(advice).child(actions);
        look::over(cx).w(px(266.0)).p(Space::Medium).child(body)
    }
}
