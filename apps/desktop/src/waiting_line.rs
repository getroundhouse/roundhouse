use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, ParentElement as _, SharedString, Styled as _};
use look::TaskRing;

/// The ring holds still under Reduce Motion, and in pictures of the app.
pub(crate) fn waiting_line(said: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .gap(look::Space::Small)
        .text_color(look::colors(cx).text_muted)
        .child(look::task_ring(TaskRing::Running, cx))
        .child(said.into())
}
