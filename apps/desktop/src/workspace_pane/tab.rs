use gpui_kit::component::IconName;
use gpui_kit::{Context, ElementId, Window};

use super::WorkspacePane;

/// The tab under it doesn't take the click too.
pub(super) fn close_button(
    id: impl Into<ElementId>,
    tooltip: &'static str,
    cx: &mut Context<WorkspacePane>,
    close: impl Fn(&mut WorkspacePane, &mut Window, &mut Context<WorkspacePane>) + 'static,
) -> look::Button {
    look::icon_button(id, look::ButtonKind::Borderless, look::ControlSize::Small, IconName::Close)
        .tooltip(tooltip)
        .on_click(cx.listener(move |t, _, window, cx| {
            cx.stop_propagation();
            close(t, window, cx);
        }))
}
