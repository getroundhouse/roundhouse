use client_ui::performance::{self, Destination, Location};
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
    let remote = app.read(cx).hub.remote.as_ref().map(|hub| (hub.hub_name.clone(), hub.relay.is_some()));
    let destination = match &remote {
        Some((name, relay)) => Destination::Paired { name, relay: *relay },
        None => Destination::Here(crate::names::THIS_MACHINE),
    };
    let panel = performance::panel(Some((&hub, destination)), Location::Desktop, window, cx);
    div().relative().size_full().child(app).children(panel).into_any_element()
}
