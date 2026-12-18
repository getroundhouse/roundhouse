use std::sync::Arc;

use gpui_kit::PlatformTextSystem;
use image::RgbaImage;
use spec_screens::Picture;

use crate::{gallery, phone, settings};

#[derive(Clone, Copy)]
pub struct Scene {
    /// The scene's name within its app.
    pub name: &'static str,
    source: Source,
}

#[derive(Clone, Copy)]
enum Source {
    Page(settings::State),
    Desktop(&'static gallery::Screen),
    Mobile(&'static phone::Screen, phone::Device),
}

pub struct Capture {
    pub picture: Picture,
    /// A desktop scene can show just one part of its window. Mobile scenes already show the whole device.
    pub window: Option<RgbaImage>,
    /// Keep the image for diagnosis even when the expected layout couldn't be captured.
    pub problems: Vec<String>,
}

/// Desktop scenes with an approved picture in the gallery.
pub fn desktop() -> impl Iterator<Item = Scene> {
    gallery::screens().map(|s| Scene { name: s.name, source: Source::Desktop(s) })
}

pub fn mobile() -> impl Iterator<Item = Scene> {
    phone::screens().map(|(s, device)| Scene { name: s.name, source: Source::Mobile(s, device) })
}

/// Additional app states used to compare designs on boards.
fn all_desktop() -> impl Iterator<Item = Scene> {
    let boards = gallery::boards::screens().map(|s| Scene { name: s.name, source: Source::Desktop(s) });
    let pages = settings::PAGES.iter().map(|&(name, state)| Scene { name, source: Source::Page(state) });
    desktop().chain(boards).chain(pages)
}

/// The names accepted by [`find`], including the app prefix.
pub fn names() -> impl Iterator<Item = String> {
    all_desktop().map(|s| s.name.to_owned()).chain(mobile().map(|s| format!("phone/{}", s.name)))
}

/// Mobile names start with `phone/`, including those drawn on an iPad.
pub fn find(name: &str) -> Option<Scene> {
    match name.strip_prefix("phone/") {
        Some(mobile_name) => mobile().find(|scene| scene.name == mobile_name),
        None => all_desktop().find(|scene| scene.name == name),
    }
}

impl Scene {
    /// Draws from scratch, without reading or updating an approved picture.
    pub fn draw(self, text: &Arc<dyn PlatformTextSystem>) -> Capture {
        match self.source {
            Source::Page(state) => Capture { picture: state.draw(text), window: None, problems: Vec::new() },
            Source::Desktop(screen) => {
                let (picture, window, problems) = gallery::take_with_its_window(screen, text);
                Capture { picture, window: Some(window), problems }
            }
            Source::Mobile(screen, device) => {
                Capture { picture: phone::take(screen, device, text), window: None, problems: Vec::new() }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    #[test]
    fn each_scene_has_a_unique_name_that_finds_it() {
        let mut seen = HashSet::new();
        for name in super::names() {
            let scene = super::find(&name).unwrap();
            assert_eq!(scene.name, name.strip_prefix("phone/").unwrap_or(&name));
            assert!(seen.insert(name.clone()), "duplicate scene {name}");
        }
    }
}
