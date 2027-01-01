//! Handing a file on this computer to its file manager, or to the app it opens that kind of file in.

use std::path::Path;

use gpui_kit::{App, Global};

/// Only the app as it runs has one, since a test's platform can't, so a test or a picture of the app opens nothing.
pub(crate) struct SystemOpens;

impl Global for SystemOpens {}

pub(crate) fn open_with_system(path: &Path, cx: &mut App) {
    #[cfg(any(test, feature = "testing"))]
    cx.default_global::<Asked>().opened.push(path.to_path_buf());
    if cx.has_global::<SystemOpens>() {
        cx.open_with_system(path);
    }
}

pub(crate) fn show_in_folder(path: &Path, cx: &mut App) {
    #[cfg(any(test, feature = "testing"))]
    cx.default_global::<Asked>().shown.push(path.to_path_buf());
    if cx.has_global::<SystemOpens>() {
        cx.reveal_path(path);
    }
}

#[cfg(any(test, feature = "testing"))]
#[derive(Default)]
struct Asked {
    opened: Vec<std::path::PathBuf>,
    shown: Vec<std::path::PathBuf>,
}

#[cfg(any(test, feature = "testing"))]
impl Global for Asked {}

#[cfg(any(test, feature = "testing"))]
pub fn opened_with_system(cx: &App) -> Vec<std::path::PathBuf> {
    cx.try_global::<Asked>().map_or_default(|asked| asked.opened.clone())
}

#[cfg(any(test, feature = "testing"))]
pub fn shown_in_folder(cx: &App) -> Vec<std::path::PathBuf> {
    cx.try_global::<Asked>().map_or_default(|asked| asked.shown.clone())
}
