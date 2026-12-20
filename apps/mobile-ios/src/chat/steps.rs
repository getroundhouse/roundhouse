use client_core::records::Snapshot;
use gpui_kit::{AnyElement, Context, Window};

use super::view::ChatView;

impl ChatView {
    pub(super) fn sync_steps(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else { return };
        let todos = records.todos(&shown.session).filter(|list| !list.items.is_empty());
        let list_changed = shown.todos.as_ref() != todos;
        let state_changed = shown.steps.sync(todos);
        if list_changed {
            shown.todos = todos.cloned();
        }
        if list_changed || state_changed {
            cx.notify();
        }
    }

    pub(super) fn steps_tray(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = self.shown.as_ref()?;
        let todos = shown.todos.as_ref()?;
        let working = shown.session.status.in_turn();
        let this = cx.weak_entity();
        let section = client_ui::steps_tray(
            todos,
            shown.steps.is_open(),
            working,
            move |_, cx| {
                let _ = this.update(cx, Self::toggle_steps);
            },
            window,
            cx,
        )?;
        client_ui::composer_tray(vec![section], window, cx)
    }

    fn toggle_steps(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.shown {
            shown.steps.toggle(shown.todos.as_ref());
            cx.notify();
        }
    }
}
