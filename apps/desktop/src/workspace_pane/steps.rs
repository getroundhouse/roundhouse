use gpui_kit::{AnyElement, Context, Window};
use protocol::model::ChatId;

use super::WorkspacePane;

impl WorkspacePane {
    pub(super) fn steps_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.controls()?;
        let todos = self.shown.all().todos(&chat.id)?;
        let open = self.chats.get(&chat.id).is_some_and(|chat| chat.steps.is_open());
        let working = chat.in_turn();
        let (this, id) = (cx.weak_entity(), chat.id.clone());
        client_ui::steps_tray(
            todos,
            open,
            working,
            move |_, cx| {
                let _ = this.update(cx, |pane, cx| pane.toggle_steps(&id, cx));
            },
            window,
            cx,
        )
    }

    fn toggle_steps(&mut self, id: &ChatId, cx: &mut Context<Self>) {
        let todos = self.shown.all().todos(id).cloned();
        self.held(id).steps.toggle(todos.as_ref());
        cx.notify();
    }
}
