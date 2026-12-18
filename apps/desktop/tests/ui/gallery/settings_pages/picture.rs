#![cfg(test)]
use std::sync::Arc;

use gpui_kit::{PlatformTextSystem, Render};
pub(super) use scenes::settings::snapshot;
use spec_screens::DESKTOP;

fn system() -> Arc<dyn PlatformTextSystem> {
    Arc::new(gpui_platform_apple::AppleTextSystem::new())
}

pub(super) fn draw<V: Render>(name: &str, width: f32, height: f32, view: V) -> Vec<String> {
    let picture = scenes::settings::draw(&system(), width, height, view);
    DESKTOP.look_at(&format!("settings-pages/{name}"), &picture)
}

pub(super) fn page(name: &str) -> Vec<String> {
    let scene = scenes::find(name).unwrap();
    DESKTOP.look_at(name, &scene.draw(&system()).picture)
}
