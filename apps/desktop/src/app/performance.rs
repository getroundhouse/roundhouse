use client_ui::performance::{self, Location};
use gpui_kit::{AnyElement, App, Context, Entity, IntoElement as _, ParentElement as _, Styled as _, Window, div};

use super::AppView;
use crate::TogglePerformanceStats;

pub(super) fn toggle(_: &mut AppView, _: &TogglePerformanceStats, window: &mut Window, cx: &mut Context<AppView>) {
    performance::toggle(window);
    cx.notify();
}

pub(super) fn over(app: Entity<AppView>, window: &mut Window, cx: &mut App) -> AnyElement {
    if window.frame_history().is_none() {
        return app.into_any_element();
    }
    let hub = app.read(cx).hub().clone();
    let panel = performance::panel(Some(&hub), Location::Desktop, window, cx);
    div().relative().size_full().child(app).children(panel).into_any_element()
}
