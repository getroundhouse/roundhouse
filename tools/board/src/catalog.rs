use std::sync::Arc;

use desktop_scenes::Capture;
use gpui_kit::PlatformTextSystem;

pub(crate) enum Scene {
    Desktop(desktop_scenes::Scene),
    Mobile(mobile_scenes::Scene),
}

/// Boards prefix phone and tablet scenes with `phone/`.
#[cfg(test)]
pub(crate) fn names() -> impl Iterator<Item = String> {
    let desktop = desktop_scenes::all().map(|scene| scene.name().to_owned());
    let mobile = mobile_scenes::screens().map(|scene| format!("phone/{}", scene.name()));
    desktop.chain(mobile)
}

pub(crate) fn find(name: &str) -> Option<Scene> {
    match name.strip_prefix("phone/") {
        Some(mobile) => mobile_scenes::screens().find(|s| s.name() == mobile).map(Scene::Mobile),
        None => desktop_scenes::find(name).map(Scene::Desktop),
    }
}

impl Scene {
    pub(crate) fn draw(self, text: &Arc<dyn PlatformTextSystem>) -> Capture {
        match self {
            Self::Desktop(scene) => scene.draw(text),
            Self::Mobile(scene) => scene.draw(text).into(),
        }
    }
}
