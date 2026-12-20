//! A test's app can't quit, so it counts each time it would have.

#![cfg(test)]

use desktop::app::Quitting;
use gpui_kit::{App, Global, VisualTestContext};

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
    /// As a person closes the window, and the system then does once the app says it may, so it quits once what it
    /// saves is saved, as it does then.
    pub(crate) fn close_to_quit(&mut self) {
        assert!(
            VisualTestContext::from_window(self.handle, self.cx).simulate_close(),
            "with nothing to lose, it closes"
        );
        self.handle.update(self.cx, |_, window, _| window.remove_window()).unwrap();
        waiting::thread::until(super::TIMEOUT, "quitting", || {
            self.cx.run_until_parked();
            self.quits() == 1
        });
    }

    /// From the menu, as a person quits, so quitting waits for what's on its way. Then the app goes, as a test's app
    /// does only once it's told to.
    pub(crate) fn quit(&mut self) {
        choose(self, QUIT.0, QUIT.1);
        self.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
        self.cx.update(App::shutdown);
    }
}
