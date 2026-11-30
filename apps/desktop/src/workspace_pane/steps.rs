//! The composer tray above a chat's composer: the agent's current steps stacked above any queued prompts.

use client_core::records::Snapshot;
use gpui_kit::{AnyElement, Context};
use protocol::model::SessionId;

use super::WorkspacePane;

impl WorkspacePane {
    /// What's docked directly above the composer: the agent's current steps on top, then queued prompts against the
    /// composer, sharing one tray frame when both are active.
    pub(super) fn composer_tray(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mut sections = Vec::new();
        if let Some(steps) = self.steps_section(cx) {
            sections.push(steps);
        }
        if let Some(queue) = self.queue_card(cx) {
            sections.push(queue);
        }
        client_ui::composer_tray(sections, cx)
    }

    fn steps_section(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let session = self.session()?;
        let todos = self.shown.all().todos(session)?;
        let open = self.chats.get(&session.id).is_some_and(|chat| chat.steps.is_open());
        let working = session.status.in_turn();
        let (this, id) = (cx.weak_entity(), session.id.clone());
        client_ui::steps_tray(
            todos,
            open,
            working,
            move |_, cx| {
                let _ = this.update(cx, |pane, cx| pane.toggle_steps(&id, cx));
            },
            cx,
        )
    }

    fn toggle_steps(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let todos = self.shown.session(id).and_then(|session| self.shown.all().todos(session)).cloned();
        self.held(id).steps.toggle(todos.as_ref());
        cx.notify();
    }

    /// Keeps each chat's steps tray toggle state in sync with its current `SessionTodos` observation.
    pub(super) fn sync_steps_state(&mut self, records: &Snapshot) {
        for (id, chat) in &mut self.chats {
            let todos = self.shown.session(id).and_then(|session| records.todos(session));
            chat.steps.sync(todos);
        }
    }
}
