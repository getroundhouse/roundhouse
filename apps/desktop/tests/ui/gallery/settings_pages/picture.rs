#![cfg(test)]
use std::sync::Arc;

use client_core::records::{HubRecords, Snapshot};
use gpui_kit::{
    AppContext as _, Context, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window, div,
    px, size,
};
use look::{Space, Type, Typeset as _};
use spec_screens::DESKTOP;
use test_hub::NOW_MS;

use super::super::headless;

pub(super) fn snapshot(list: protocol::model::Records) -> Snapshot {
    let mut records = HubRecords::default();
    records.apply_list(list);
    records.snapshot()
}

struct Page<V: Render>(gpui_kit::Entity<V>);

impl<V: Render> Render for Page<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = look::colors(cx);
        let surface =
            div().size_full().p(Space::XXLarge).bg(colors.pane).typeset(Type::Body, window).text_color(colors.text);
        surface.child(self.0.clone())
    }
}

pub(super) fn draw<V: Render>(name: &str, width: f32, height: f32, view: V) -> Vec<String> {
    let system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
    let mut cx = headless::app(&system);
    let size = size(px(width), px(height));
    let picture = headless::draw(&mut cx, size, move |cx| {
        look::hold_still(NOW_MS, cx);
        Page(cx.new(|_| view))
    });
    DESKTOP.look_at(&format!("settings-pages/{name}"), &picture)
}
