use gpui_kit::{AppContext as _, Context, Entity, FocusHandle, Window};

use super::AppView;
use crate::settings::{Asking, OfHub, PageId};

pub(super) struct Shown {
    focus_before: Option<FocusHandle>,
    /// `None` for the first page. Kept only while Settings shows, so it opens on its first page unless it's opened
    /// at another.
    pub(super) chosen: Entity<Option<PageId>>,
}

impl AppView {
    pub(super) fn settings_of_hub(&self, cx: &Context<Self>) -> OfHub {
        let asking = self.feed().filter(|_| self.is_connected()).map(|feed| Asking { hub: self.linked.clone(), feed });
        let this = cx.weak_entity();
        let manage = std::rc::Rc::new(move |id, window: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |this, cx| this.manage_repositories(Some(id), window, cx));
        });
        let this = cx.weak_entity();
        let opened = std::rc::Rc::new(
            move |made: protocol::client::new_workspace::NewWorkspaceMade,
                  window: &mut Window,
                  cx: &mut gpui_kit::App| {
                let _ = this.update(cx, |view, cx| {
                    view.read_records(cx);
                    view.close_settings(window, cx);
                    view.select(made.workspace.id, cx);
                    if let Some(error) = made.unchosen.or_else(|| made.unsent.map(|unsent| unsent.error)) {
                        view.show_error(error.message, cx);
                    }
                });
            },
        );
        OfHub { opened, manage, records: self.records.clone(), asking, tool_sign_in: self.tool_sign_in.clone() }
    }

    pub(super) fn settings_open(&self) -> bool {
        self.settings.is_some()
    }

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(None, window, cx);
    }

    /// Opening Settings again keeps the current page unless the caller names one.
    pub(crate) fn open_settings_at(&mut self, page: Option<PageId>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shown) = &self.settings {
            if page.is_some() && shown.chosen.read(cx) != &page {
                shown.chosen.update(cx, |chosen, cx| {
                    *chosen = page;
                    cx.notify();
                });
            }
            return;
        }
        self.settings = Some(Shown { focus_before: window.focused(cx), chosen: cx.new(|_| page) });
        crate::sounds::read_list(cx);
        window.focus(&self.settings_focus, cx);
        // The chat showing is hidden, so a reply that comes now isn't read.
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    /// A workspace selected meanwhile, as when the one showing was archived elsewhere, has focus instead, since what
    /// had it isn't drawn now.
    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.settings.take() else { return };
        // The pane must be marked visible before its focus guard can accept the returned focus.
        self.read_on_screen(window.is_window_active(), cx);
        match self.focus_once_closed.take().filter(|id| self.selected() == Some(id)) {
            Some(id) => self.focus_pane(id, window, cx),
            None => window.focus(&shown.focus_before.unwrap_or_else(|| self.focus.clone()), cx),
        }
        cx.notify();
    }
}
