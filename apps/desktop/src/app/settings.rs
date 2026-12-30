use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{AppContext as _, Context, Entity, EntityId, FocusHandle, Window};

use super::AppView;
use crate::settings::{Asking, OfHub, PageId, Releases};

/// One session for the window. Each hub keeps its own page only until Back closes the session.
#[derive(Clone, Default)]
pub(super) struct WindowSettings(Rc<RefCell<Option<Shown>>>);

struct Shown {
    opened_on: EntityId,
    focus_before: Option<FocusHandle>,
    pages: HashMap<EntityId, Entity<Option<PageId>>>,
}

impl AppView {
    pub(super) fn settings_of_hub(&self, cx: &Context<Self>) -> OfHub {
        let asking = self.feed().filter(|_| self.is_connected()).map(|feed| Asking { hub: self.linked.clone(), feed });
        let this = cx.weak_entity();
        let manage = std::rc::Rc::new(move |action, window: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |this, cx| this.project_action(action, window, cx));
        });
        let this = cx.weak_entity();
        let opened = std::rc::Rc::new(
            move |made: protocol::client::new_workspace::NewWorkspaceMade,
                  window: &mut Window,
                  cx: &mut gpui_kit::App| {
                let _ = this.update(cx, |view, cx| {
                    let id = view.received_workspace((&made.workspace).into(), cx);
                    view.close_settings(window, cx);
                    if view.workspace_to_show(&id).is_some_and(crate::sidebar::lists) {
                        if !view.panes.contains_key(&id) {
                            view.chat_to_show = Some((id.clone(), made.first_chat, None));
                        }
                        view.select(id, cx);
                    }
                    if let Some(error) = made.unchosen.or_else(|| made.unsent.map(|unsent| unsent.error)) {
                        view.show_error(error.message, cx);
                    }
                });
            },
        );
        let this = cx.weak_entity();
        let restart = Rc::new(move |window: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |view, cx| {
                // Return to the workspace for any confirmation before restarting.
                view.close_settings(window, cx);
                view.restart_to_update(cx);
            });
        });
        let this = cx.weak_entity();
        let update = Rc::new(move |cx: &mut gpui_kit::App| {
            let _ = this.update(cx, Self::update_hub);
        });
        let releases = Releases {
            app: self.hub.build_version,
            local_start: self.local_start,
            hub_version: self.hub_version(),
            service: self.service_update(),
            restart,
            update,
        };
        OfHub {
            releases,
            opened,
            manage,
            records: self.records.clone(),
            asking,
            tool_sign_in: self.tool_sign_in.clone(),
        }
    }

    pub(super) fn settings_open(&self) -> bool {
        self.visible && self.settings.0.borrow().is_some()
    }

    pub(super) fn settings_page(&self, cx: &mut Context<Self>) -> Option<Entity<Option<PageId>>> {
        if !self.visible {
            return None;
        }
        let mut session = self.settings.0.borrow_mut();
        let shown = session.as_mut()?;
        let page = shown.pages.entry(cx.entity_id()).or_insert_with(|| cx.new(|_| None));
        Some(page.clone())
    }

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(None, window, cx);
    }

    /// Opening Settings again keeps the current page unless the caller names one.
    pub(crate) fn open_settings_at(&mut self, page: Option<PageId>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        if let Some(chosen) = self.settings_page(cx) {
            if page.is_some() && chosen.read(cx) != &page {
                chosen.update(cx, |chosen, cx| {
                    *chosen = page;
                    cx.notify();
                });
            }
            return;
        }
        crate::sides::dismiss(cx);
        let opened_on = cx.entity_id();
        let pages = HashMap::from([(opened_on, cx.new(|_| page))]);
        self.settings.0.replace(Some(Shown { opened_on, focus_before: window.focused(cx), pages }));
        crate::sounds::read_list(cx);
        window.focus(&self.settings_focus, cx);
        // The chat showing is hidden, so a reply that comes now isn't read.
        self.read_on_screen(window.is_window_active(), cx);
        cx.notify();
    }

    /// A workspace selected meanwhile, as when the one showing was archived elsewhere, has focus instead, since what
    /// had it isn't drawn now.
    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        let Some(shown) = self.settings.0.take() else { return };
        // The pane must be marked visible before its focus guard can accept the returned focus.
        self.read_on_screen(window.is_window_active(), cx);
        match self.focus_once_closed.take().filter(|id| self.selected() == Some(id)) {
            Some(id) => self.focus_pane(id, window, cx),
            None if shown.opened_on == cx.entity_id() => {
                window.focus(&shown.focus_before.unwrap_or_else(|| self.focus.clone()), cx);
            }
            None => self.focus_what_shows(window, cx),
        }
        cx.notify();
    }
}
