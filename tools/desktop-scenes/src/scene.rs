use std::sync::Arc;

use gpui_kit::PlatformTextSystem;
use image::RgbaImage;
use spec_screens::Picture;

use crate::{gallery, settings};

#[derive(Clone, Copy)]
pub struct Scene(Source);

#[derive(Clone, Copy)]
enum Source {
    Page(&'static str, settings::State),
    Screen(&'static gallery::Screen),
}

pub struct Capture {
    pub picture: Picture,
    pub window: SceneWindow,
    /// Keep the image for diagnosis even when the expected layout couldn't be captured.
    pub problems: Vec<String>,
}

/// A desktop scene keeps one copy of the window, even when a board asks for both views.
pub enum SceneWindow {
    /// Only captures of the desktop app have a window.
    Unavailable,
    SameAsPicture,
    CroppedFrom(RgbaImage),
}

/// Desktop scenes with an approved picture in the gallery.
pub fn screens() -> impl Iterator<Item = Scene> {
    gallery::screens().map(|s| Scene(Source::Screen(s)))
}

/// Includes the extra states and individual settings pages that boards can draw.
pub fn all() -> impl Iterator<Item = Scene> {
    let boards = gallery::boards::screens().map(|s| Scene(Source::Screen(s)));
    let pages = settings::PAGES.iter().map(|&(name, state)| Scene(Source::Page(name, state)));
    screens().chain(boards).chain(pages)
}

pub fn find(name: &str) -> Option<Scene> {
    all().find(|scene| scene.name() == name)
}

impl Scene {
    pub fn name(self) -> &'static str {
        match self.0 {
            Source::Page(name, _) => name,
            Source::Screen(screen) => screen.name,
        }
    }

    pub fn draw(self, text: &Arc<dyn PlatformTextSystem>) -> Capture {
        match self.0 {
            Source::Page(_, state) => state.draw(text).into(),
            Source::Screen(screen) => gallery::take_with_its_window(screen, text),
        }
    }
}

impl From<Picture> for Capture {
    fn from(picture: Picture) -> Self {
        Self { picture, window: SceneWindow::Unavailable, problems: Vec::new() }
    }
}
