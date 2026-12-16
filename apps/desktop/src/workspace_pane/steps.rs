use gpui_kit::{AnyElement, Context, Window};
use protocol::model::SessionId;

use super::WorkspacePane;

impl WorkspacePane {
    pub(super) fn steps_section(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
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
            window,
            cx,
        )
    }

    fn toggle_steps(&mut self, id: &SessionId, cx: &mut Context<Self>) {
        let todos = self.shown.session(id).and_then(|session| self.shown.all().todos(session)).cloned();
        self.held(id).steps.toggle(todos.as_ref());
        cx.notify();
    }
}
