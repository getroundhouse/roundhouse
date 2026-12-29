//! A test's app can't quit, so it counts each time it would have.

#![cfg(test)]

use std::task::{Context, Waker};
use std::time::Duration;

use desktop::app::Quitting;
use gpui_kit::{App, Global, VisualTestContext};
use protocol::client::ClientRequest;
use test_hub::{HeldList, TestHub};

use super::Ui;
use crate::menus::{QUIT, choose};

#[derive(Default)]
struct Quits(usize);

impl Global for Quits {}

pub(super) fn as_the_app_does(cx: &mut App) {
    desktop::quit_once_it_closes(|cx| cx.default_global::<Quits>().0 += 1, cx);
}

pub(crate) fn quits(cx: &App) -> usize {
    cx.try_global::<Quits>().map_or(0, |quits| quits.0)
}

impl Ui<'_> {
    pub(crate) fn quits(&mut self) -> usize {
        self.cx.read(quits)
    }

    pub(crate) fn expire_quit_immediately(&mut self) {
        self.cx.update(|cx| cx.set_global(desktop::Timers { keeping: Duration::ZERO, ..desktop::Timers::DEFAULT }));
    }

    /// Leave an unsent draft so that an expired Quit asks before losing it.
    pub(crate) fn leave_unsent_draft(&mut self, hub: &TestHub) -> HeldList {
        self.expire_quit_immediately();
        self.open_new_workspace();
        // GPUI runs All files on the test thread. Holding its reply would stop the test from releasing the draft.
        let save = hub.wire().hold(|request| matches!(request, ClientRequest::NewWorkspaceDraftKeep(_)));
        self.input("half a thought");
        self.press("escape");
        self.wait("the draft save to reach the wire", |_| save.held() == 1);
        save
    }

    /// Put the app's deadline beyond the test's failure limit so it can't make a missing reply look like success.
    pub(crate) fn allow_quit_to_finish(&mut self) {
        self.cx.update(|cx| cx.set_global(desktop::Timers { keeping: super::TIMEOUT * 2, ..desktop::Timers::DEFAULT }));
    }

    pub(crate) fn wait_for_quit_to_start(&mut self) {
        let tasks = self.cx.read(desktop::app_tasks).unwrap();
        self.wait("Quit to start waiting on app tasks", |_| tasks.wait_started());
        assert_eq!(self.view().quitting, Quitting::Waiting);
    }

    /// Poll GPUI's registered callback ourselves so a held task can be released outside GPUI's shutdown limit.
    pub(crate) fn start_native_quit(&mut self) -> impl Future<Output = ()> + use<> {
        let mut wait = Box::pin(self.cx.update(desktop::app::native_quit));
        assert!(wait.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_pending());
        let tasks = self.cx.read(desktop::app_tasks).unwrap();
        self.wait("native Quit to wait on app tasks", |_| tasks.wait_started());
        assert!(!tasks.is_empty());
        wait
    }

    /// As a person closes the window, and the system then does once the app says it may, so it quits once what it
    /// saves is saved, as it does then.
    pub(crate) fn close_window_to_quit(&mut self) {
        assert!(
            VisualTestContext::from_window(self.handle, self.cx).simulate_close(),
            "with nothing to lose, it closes"
        );
        self.handle.update(self.cx, |_, window, _| window.remove_window()).unwrap();
    }

    pub(crate) fn close_to_quit(&mut self) {
        self.close_window_to_quit();
        self.wait_for_window_quit();
    }

    pub(crate) fn wait_for_window_quit(&mut self) {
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
