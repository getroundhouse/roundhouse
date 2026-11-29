//! When closing a window quits the app, by the app's own rule, which a test's app goes by too. It can't quit, so it
//! counts each time it would have.

#![cfg(test)]

use gpui_kit::{App, Global};

#[cfg(target_os = "macos")]
use super::Ui;

/// How many times the app would have quit.
#[derive(Default)]
struct Quits(usize);

impl Global for Quits {}

/// Has closing a window quit the app as it would as the app runs, counting each quit.
pub(super) fn as_the_app_does(cx: &mut App) {
    desktop::quit_once_it_closes(|cx| cx.default_global::<Quits>().0 += 1, cx);
}

/// Only a Mac's dictation tests close a window other than the app's own, so only they count quits.
#[cfg(target_os = "macos")]
impl Ui<'_> {
    /// How many times closing a window would have quit the app.
    pub(crate) fn quits(&mut self) -> usize {
        self.cx.read(|cx| cx.try_global::<Quits>().map_or(0, |quits| quits.0))
    }
}
