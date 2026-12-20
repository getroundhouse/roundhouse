use desktop::app::AppView;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, InputEvent as _, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, point, px};

use super::{Driver, selected_pane};
use crate::support::{Cells, in_window, menu_item};

impl Driver {
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn hover_tab(&mut self, position: usize) {
        self.frame();
        let view = self.view.clone();
        let chat = self.cx.update(|cx| {
            let pane = selected_pane(view.read(cx)).unwrap();
            let open: Vec<_> = pane.read(cx).sessions().iter().filter(|s| s.closed_at_ms.is_none()).collect();
            open[position].id.clone()
        });
        self.point(format!("chat-{chat}"));
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn point(&mut self, id: impl Into<gpui_kit::SharedString>) {
        let id = gpui_kit::ElementId::from(id.into());
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.hover(id, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn drag_left_edge(&mut self, width: Pixels) {
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let from = window.find("left-sidebar-edge").bounds().center();
                window.drag(from, point(width, from.y), cx);
            })
            .unwrap();
        self.move_away();
    }

    /// Moves the pointer a little way down to start the drag, as GPUI waits for, without letting go.
    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn drag(&mut self, id: &'static str, down: Pixels) {
        let id = gpui_kit::ElementId::from(gpui_kit::SharedString::from(id));
        self.wait_for(&id);
        let from = self.cx.update_window(self.handle, |_, window, _| window.find(id).bounds().center()).unwrap();
        let started = from + point(px(0.0), px(4.0));
        let press = MouseDownEvent { button: MouseButton::Left, position: from, click_count: 1, ..Default::default() };
        let held =
            |position| MouseMoveEvent { position, pressed_button: Some(MouseButton::Left), ..Default::default() };
        let events = [press.to_platform_input(), held(started).to_platform_input()];
        for event in events.into_iter().chain([held(from + point(px(0.0), down)).to_platform_input()]) {
            self.cx.update_window(self.handle, |_, window, cx| window.dispatch_event(event, cx)).unwrap();
            self.frame();
        }
    }

    #[expect(clippy::expect_used, clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn select_in_terminal(&mut self, from: Cells, to: Cells) {
        self.frame();
        let in_front = |view: &AppView, cx: &App| selected_pane(view).and_then(|pane| pane.read(cx).terminal());
        let terminal = self.cx.update(|cx| in_front(self.view.read(cx), cx)).expect("a terminal in front");
        let cell = self.cx.update(|cx| terminal.read(cx).cell_size());
        self.cx
            .update_window(self.handle, |_, window, cx| {
                let (from, to) = (in_window(window, cell, from), in_window(window, cell, to));
                window.drag(from, to, cx);
            })
            .unwrap();
        self.wait("the selection to show", |view, cx| {
            in_front(view, cx).is_some_and(|terminal| terminal.read(cx).shows_a_selection())
        });
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn right_click(&mut self, id: &'static str) {
        let id = gpui_kit::ElementId::from(gpui_kit::SharedString::from(id));
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.right_click(id, cx)).unwrap();
        // The menu opens on the next frame.
        self.frame();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn click_item(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| menu_item(window, label)).unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn point_item(&mut self, label: &str) {
        self.frame();
        let id = self.cx.update_window(self.handle, |_, window, _| menu_item(window, label)).unwrap();
        self.cx.update_window(self.handle, |_, window, cx| window.hover(id, cx)).unwrap();
    }

    #[expect(clippy::unwrap_used, reason = "a failed step invalidates the scene")]
    pub(super) fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        let id = id.into();
        self.wait_for(&id);
        self.cx.update_window(self.handle, |_, window, cx| window.click(id, cx)).unwrap();
    }
}
