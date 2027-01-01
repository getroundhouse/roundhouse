#![cfg(test)]
use std::sync::Arc;

pub(super) use desktop_scenes::settings::snapshot;
use gpui_kit::{PlatformTextSystem, Render};
use spec_screens::DESKTOP;

fn system() -> Arc<dyn PlatformTextSystem> {
    Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

pub(super) fn draw<V: Render>(name: &str, width: f32, height: f32, view: V) -> Vec<String> {
    let picture = desktop_scenes::settings::draw(&system(), width, height, view);
    DESKTOP.look_at(&format!("settings-pages/{name}"), &picture)
}

pub(super) fn page(name: &str) -> Vec<String> {
    let scene = desktop_scenes::find(name).unwrap();
    DESKTOP.look_at(name, &scene.draw(&system()).picture)
}
