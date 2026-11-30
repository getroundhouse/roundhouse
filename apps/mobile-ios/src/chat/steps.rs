//! The agent's current steps strip directly above the phone's composer.

use client_core::records::Snapshot;
use gpui_kit::{AnyElement, Context};

use super::view::ChatView;

impl ChatView {
    /// Updates the shown chat's cached step list and toggle state from `records`, notifying the view if it changed.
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

    /// The full-width steps strip docked above the composer, or `None` when the chat has no steps.
    pub(super) fn steps_tray(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
            cx,
        )?;
        client_ui::composer_tray(vec![section], cx)
    }

    fn toggle_steps(&mut self, cx: &mut Context<Self>) {
        if let Some(shown) = &mut self.shown {
            shown.steps.toggle(shown.todos.as_ref());
            cx.notify();
        }
    }
}
