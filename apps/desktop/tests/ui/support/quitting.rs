//! A test's app can't quit, so it counts each time it would have.

#![cfg(test)]

use desktop::app::Quitting;
use gpui_kit::{App, Global};

use super::Ui;
use crate::menus::{QUIT, choose};

#[derive(Default)]
struct Quits(usize);

impl Global for Quits {}

pub(super) fn as_the_app_does(cx: &mut App) {
    desktop::quit_once_it_closes(|cx| cx.default_global::<Quits>().0 += 1, cx);
}

impl Ui<'_> {
    pub(crate) fn quits(&mut self) -> usize {
        self.cx.read(|cx| cx.try_global::<Quits>().map_or(0, |quits| quits.0))
    }
}

impl Ui<'_> {
    /// From the menu, as a person quits, so quitting waits for what's on its way. Then the app goes, as a test's app
    /// does only once it's told to.
    pub(crate) fn quit(&mut self) {
        choose(self, QUIT.0, QUIT.1);
        self.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
        self.cx.update(App::shutdown);
    }
}
