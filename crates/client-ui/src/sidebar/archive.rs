//! An archive can finish after the person has moved on to another workspace.

use gpui_kit::{
    App, ClickEvent, ElementId, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use look::{Button, ButtonKind, ControlSize, Type, Typeset as _};

use crate::recovery::{Recovery, warning};

pub fn archiving(window: &Window, cx: &App) -> impl IntoElement {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child("Archiving…")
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
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Recovery {
            id: "archive-reason",
            reason: self.reason,
            advice: self.advice,
            dismiss: self.dismiss,
            action: self.retry,
        }
    }
}
