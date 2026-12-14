use std::time::Duration;

use client_ui::performance::{self, Location};
use gpui_kit::{AnyElement, App, Context, Window};

use super::AppView;
use crate::TogglePerformanceStats;

pub(super) fn toggle(_: &mut AppView, _: &TogglePerformanceStats, window: &mut Window, cx: &mut Context<AppView>) {
    if window.frame_history().is_some() {
        window.set_frame_history(Duration::ZERO);
    } else {
        performance::show(window);
    }
    cx.notify();
}

pub(super) fn panel(app: &AppView, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    performance::panel(Some(app.hub()), Location::Desktop, window, cx)
}
