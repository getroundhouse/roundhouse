//! A test's app can't quit, so it counts each time it would have.

#![cfg(test)]

use gpui_kit::{App, Global};

#[cfg(target_os = "macos")]
use super::Ui;

#[derive(Default)]
struct Quits(usize);

impl Global for Quits {}

pub(super) fn as_the_app_does(cx: &mut App) {
    desktop::quit_once_it_closes(|cx| cx.default_global::<Quits>().0 += 1, cx);
}

/// Only a Mac's dictation tests close a window other than the app's own.
#[cfg(target_os = "macos")]
impl Ui<'_> {
    pub(crate) fn quits(&mut self) -> usize {
        self.cx.read(|cx| cx.try_global::<Quits>().map_or(0, |quits| quits.0))
    }
}
