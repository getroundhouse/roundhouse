use std::sync::Arc;

use gpui_kit::PlatformTextSystem;
use spec_screens::Picture;

use crate::phone::{self, Device, Screen};

#[derive(Clone, Copy)]
pub struct Scene {
    screen: &'static Screen,
    device: Device,
}

pub fn screens() -> impl Iterator<Item = Scene> {
    phone::screens().map(|(screen, device)| Scene { screen, device })
}

impl Scene {
    pub fn name(self) -> &'static str {
        self.screen.name
    }

    pub fn draw(self, text: &Arc<dyn PlatformTextSystem>) -> Picture {
        phone::take(self.screen, self.device, text)
    }
}
