#![cfg(test)]

use std::time::Duration;

use client_transcript::Transcript;
use desktop::app::{AppView, BuildLine, HubSource, Linking};
use desktop::checkout::Checkout;
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, ElementId, Entity, InputEvent as _, MouseMoveEvent, Pixels, ScrollDelta,
    ScrollEvent, SharedString, TestAppContext,
};
use protocol::capability::approvals::ApprovalMode;
use protocol::model::Seq;

pub(crate) const TIMEOUT: Duration = waiting::LIMIT;

/// [`Ui::wait`] is for what the app has to draw first.
pub(crate) fn wait_until(what: &str, done: impl FnMut() -> bool) {
    waiting::thread::wait(format!("timed out waiting for {what}"), done);
}

pub(crate) struct Ui<'a> {
    pub(crate) cx: &'a mut TestAppContext,
    pub(crate) handle: AnyWindowHandle,
    pub(crate) view: Entity<AppView>,
    pub(crate) seen_approval: Seq,
    pub(super) client_dir: Option<super::direct::ClientDir>,
    pub(super) hub_source: HubSource,
}

impl<'a> Ui<'a> {
    pub(crate) fn open_window(cx: &'a mut TestAppContext, hub: HubSource, checkout: Option<Checkout>) -> Self {
        // A hub answers on real threads, which the scheduler otherwise reports as nondeterminism.
        cx.executor().allow_parking();
        // Shutting down waits on those threads for as long as GPUI gives the app. Left as it is, the scheduler gives up
        // after however many of its steps it picks at random, which can be one.
        cx.executor().set_block_on_ticks(usize::MAX..=usize::MAX);
        cx.update(gpui_kit::init);
        // A test's clock stands still, so anything that moves would stay where it starts. `motion.rs` has how a test of
        // something that moves plays it.
        cx.update(|cx| cx.set_reduce_motion(true));
        cx.update(super::quitting::as_the_app_does);
        let hub_source = hub.clone();
        let opening = cx.update(|cx| desktop::open_main_window(hub, checkout, desktop::Opens::WhereItWasLeft, cx));
        let (handle, view) = cx.foreground_executor().block_test(opening).unwrap();
        Self { cx, handle, view, seen_approval: Seq::default(), client_dir: None, hub_source }
    }

    pub(super) fn wait_to_connect(&mut self) {
        self.wait("the app to connect", |ui| matches!(ui.view().linking(), Linking::Ready));
    }

    pub(crate) fn build_line(&mut self) -> BuildLine {
        let view = self.view.clone();
        self.cx.update(|cx| view.read(cx).build_line(cx))
    }

    pub(crate) fn has(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.try_find(id).is_some()).unwrap()
    }

    pub(crate) fn bounds(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds()).unwrap()
    }

    /// Whether no workspace is being made, archived or restored.
    pub(crate) fn is_free(&self) -> bool {
        self.cx.read_entity(&self.view, AppView::is_free)
    }

    pub(crate) fn creating_in(&self) -> Option<protocol::model::ProjectId> {
        self.cx.read_entity(&self.view, |view, cx| view.creating_in(cx).cloned())
    }

    pub(crate) fn view(&self) -> AppViewRef<'_> {
        AppViewRef(
            self.cx.read_entity(&self.view, |view, _| std::ptr::from_ref::<AppView>(view)),
            std::marker::PhantomData,
        )
    }

    /// A session's status and the transcript's events come apart, so either can arrive first, and the transcript can
    /// have it before it draws it, so a test waits for what it clicks.
    #[track_caller]
    pub(crate) fn next_open_approval(&mut self) -> Seq {
        let seen = self.seen_approval;
        let newest = |ui: &Self| {
            let approvals = ui.transcript().map(|t| ui.cx.read_entity(&t, |t, _| t.open_approvals()));
            approvals.into_iter().flatten().map(|event| event.seq).filter(|seq| *seq > seen).max()
        };
        self.wait("the transcript to show the approval", |ui| newest(ui).is_some());
        self.seen_approval = newest(self).unwrap();
        self.seen_approval
    }

    /// Draws frames until `done`, on real time, since a hub answers on its own threads. One that times out says what
    /// the window showed.
    #[track_caller]
    pub(crate) fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let frame_then = |ui: &mut Self| {
            ui.frame();
            done(ui)
        };
        waiting::thread::wait_or_say(what, self, frame_then, Ui::texts_shown);
    }

    /// Waits as `wait` does, running one task at a time rather than all that can run, for a test of what shows
    /// between two of them, such as the frame after a file is read and before its lines are made.
    pub(crate) fn wait_a_task_at_a_time(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let task_then = |ui: &mut Self| {
            ui.cx.executor().tick();
            done(ui)
        };
        waiting::thread::wait_or_say(what, self, task_then, Ui::texts_shown);
    }

    /// Waits as `wait` does, and says what `said` gives too if it times out, for a wait on what the window doesn't
    /// show, such as which of a chat's rows are loaded.
    #[track_caller]
    pub(crate) fn wait_saying(
        &mut self,
        what: &str,
        mut done: impl FnMut(&mut Self) -> bool,
        said: impl FnOnce(&mut Self) -> String,
    ) {
        let frame_then = |ui: &mut Self| {
            ui.frame();
            done(ui)
        };
        let said = |ui: &mut Self| format!("{}; {}", said(ui), ui.texts_shown());
        waiting::thread::wait_or_say(what, self, frame_then, said);
    }

    /// Waits for the commands the app would wait for on exit.
    #[track_caller]
    pub(crate) fn wait_for_commands(&mut self) {
        self.frame();
        let finished = self.view().hub().commands().finished();
        self.wait("the pending commands to finish", |_| finished.try_recv().is_ok());
        self.frame();
    }

    /// Waits for both in-flight commands and in-flight reads to finish and for the UI to process their replies.
    #[track_caller]
    pub(crate) fn wait_for_hub_work(&mut self) {
        self.frame();
        let commands = self.view().hub().commands().finished();
        let reads = self.view().hub().reads().finished();
        self.wait("the pending hub commands and reads to finish", |_| {
            commands.try_recv().is_ok() || commands.is_disconnected()
        });
        self.wait("the pending hub reads to finish", |_| reads.try_recv().is_ok() || reads.is_disconnected());
        self.frame();
    }

    /// In a test, GPUI draws a window as soon as something in it has changed. This doesn't redraw the whole window, as
    /// the kit's `render_frame` would, which would hide a view that forgot to `notify`.
    pub(crate) fn frame(&mut self) {
        self.cx.run_until_parked();
    }

    /// Lets nothing else run, as a frame that something else brings does while what's arrived waits to be taken up.
    /// Only for a test of what that frame shows, since it draws views that didn't say they changed.
    pub(crate) fn redraw(&mut self) {
        self.cx.update_window(self.handle, |_, window, cx| window.render_frame(cx)).unwrap();
    }

    pub(crate) fn bring_to_front(&mut self) {
        self.cx.update_window(self.handle, |_, window, _| window.activate_window()).unwrap();
        self.frame();
    }

    pub(crate) fn send_to_back(&mut self) {
        gpui_kit::VisualTestContext::from_window(self.handle, self.cx).deactivate_window();
        self.frame();
    }

    pub(crate) fn hover(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, cx| window.between_frames().hover(id, cx)).unwrap();
        self.frame();
    }

    /// Whether `id` is drawn and on, so a wait for a button to come on doesn't end while it's missing.
    pub(crate) fn on(&mut self, id: impl Into<ElementId>) -> bool {
        self.drawn_off(id) == Some(false)
    }

    /// Whether `id` is drawn and off. What it didn't draw isn't off but gone.
    pub(crate) fn off(&mut self, id: impl Into<ElementId>) -> bool {
        self.drawn_off(id) == Some(true)
    }

    /// What `id` says to an assistive app, such as a button's words.
    pub(crate) fn label(&mut self, id: impl Into<ElementId>) -> Option<String> {
        let id = id.into();
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, _| window.try_find(id).and_then(|e| e.label().map(str::to_string)))
            .unwrap()
    }

    /// The kit says only that an element is off, so one it doesn't say that of is on.
    fn drawn_off(&mut self, id: impl Into<ElementId>) -> Option<bool> {
        let id = id.into();
        self.frame();
        let found = self.cx.update_window(self.handle, |_, window, _| window.try_find(id).map(|e| e.disabled()));
        found.unwrap().map(|off| off == Some(true))
    }

    pub(crate) fn visible(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.frame();
        self.cx.update_window(self.handle, |_, window, _| window.try_find(id).is_some_and(|e| e.visible())).unwrap()
    }

    /// Down the page is a negative `y`. Not the kit's `scroll`, which redraws the whole window with `render_frame`,
    /// which would hide a view that forgot to `notify`, and in a test that turns the wheel often takes most of its
    /// time.
    pub(crate) fn scroll(&mut self, id: impl Into<ElementId>, delta: ScrollDelta) {
        let id = id.into();
        self.frame();
        let position = self
            .cx
            .update_window(self.handle, |_, window, _| {
                let target = window.find(id.clone());
                assert!(target.visible(), "{id:?} isn't visible to scroll");
                target.bounds().center()
            })
            .unwrap();
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let event = MouseMoveEvent { position, modifiers: window.modifiers(), ..Default::default() };
                window.dispatch_event(event.to_platform_input(), cx);
            })
            .unwrap();
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let event = ScrollEvent { position, delta, modifiers: window.modifiers(), ..Default::default() };
                window.dispatch_event(event.to_platform_input(), cx);
            })
            .unwrap();
        self.frame();
    }

    /// Types each character as a keystroke without forcing a full window redraw after every one, as the kit's `input`
    /// does, which would hide a view that forgot to `notify` and costs a frame per character.
    pub(crate) fn input(&mut self, text: &str) {
        self.frame();
        self.cx
            .update_window(self.handle, |_, window, cx| {
                for character in text.chars() {
                    window.between_frames().type_character(character, cx);
                }
            })
            .unwrap();
        self.frame();
    }

    pub(crate) fn press(&mut self, key: &str) {
        self.press_at_once(&[key]);
    }

    /// Presses every key before anything they started can answer.
    pub(crate) fn press_at_once(&mut self, keys: &[&str]) {
        self.cx
            .update_window(self.handle, |_, window, cx| {
                for key in keys {
                    let held = window.between_frames().key_down(key, cx);
                    window.between_frames().key_up(held, cx);
                }
            })
            .unwrap();
        self.frame();
    }

    pub(crate) fn pane(&self) -> Option<Entity<WorkspacePane>> {
        let view = self.view();
        view.selected().and_then(|id| view.panes.get(id).cloned())
    }

    pub(crate) fn transcript(&self) -> Option<Entity<Transcript>> {
        self.pane().and_then(|pane| self.cx.read_entity(&pane, |p, _| p.transcript()))
    }

    pub(crate) fn composer_text(&self) -> String {
        let pane = self.pane().unwrap();
        self.cx.read_entity(&pane, |p, cx| p.composer().read(cx).text().to_string())
    }

    pub(crate) fn pick(&mut self, picker: &str, position: usize) {
        self.click(SharedString::from(picker.to_string()));
        self.click(ElementId::Integer(position as u64));
    }

    pub(crate) fn chat_mode(&self) -> Option<ApprovalMode> {
        let pane = self.pane()?;
        self.cx.read_entity(&pane, |p, _| p.session().map(|s| s.mode))
    }
}

/// The app it showed lives on until the test has ended, after the test daemon has stopped its hubs, and connects again
/// meanwhile, which the test daemon refuses.
impl Drop for Ui<'_> {
    fn drop(&mut self) {
        let _ = self.cx.update_window(self.handle, |_, window, _| window.remove_window());
        self.cx.run_until_parked();
    }
}

/// The app's view, read without holding a borrow of the test context across a wait.
pub(crate) struct AppViewRef<'a>(pub(super) *const AppView, pub(super) std::marker::PhantomData<&'a ()>);

impl std::ops::Deref for AppViewRef<'_> {
    type Target = AppView;

    fn deref(&self) -> &AppView {
        // SAFETY: the view lives as long as the window, for the whole test, and everything here runs on
        // one thread. These borrows only last for a single read, never across a frame.
        unsafe { &*self.0 }
    }
}
