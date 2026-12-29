//! The window's keys reach nothing while nothing has focus, as "Focus stays on something that's drawn" in
//! `docs/standards/gpui.md` says.

use gpui_kit::{Context, Window};

use super::AppView;

impl AppView {
    pub(super) fn focus_what_shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if self.settings_open() {
            window.focus(&self.settings_focus, cx);
        } else if look::dialog_open(window, cx) {
            window.focus(&self.focus, cx);
        } else if let Some(page) = self.start_page() {
            page.update(cx, |page, cx| page.focus(window, cx));
        } else if self.home_drawn() {
            self.home.search.update(cx, |search, cx| search.focus(window, cx));
        } else if let Some(pane) = self.pane_to_draw() {
            pane.update(cx, |pane, cx| pane.focus_showing(window, cx));
        } else {
            window.focus(&self.focus, cx);
        }
    }
}
