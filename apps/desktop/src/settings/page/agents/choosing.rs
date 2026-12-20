//! A pending request is local UI state; the selected account comes only from the hub record.

use gpui_kit::{Context, Task};
pub(super) use protocol::client::accounts::Choice;
use protocol::model::AgentKind;

use super::kept::Kept;

#[derive(Default)]
pub(super) struct Choosing {
    pub(super) pending: Option<Task<()>>,
    pub(super) error: Option<String>,
}

impl Kept {
    pub(super) fn choose_default(&mut self, agent: AgentKind, choice: Choice, cx: &mut Context<Self>) {
        let Some(asking) = self.asking.clone() else { return };
        if self.choosing.pending.is_some() {
            return;
        }
        self.choosing.error = None;
        let choosing = asking.hub.choose_default(agent, choice);
        self.choosing.pending = Some(cx.spawn(async move |this, cx| {
            let answer = choosing.recv().await;
            let _ = this.update(cx, |this, cx| {
                this.choosing.pending = None;
                if let Err(e) = answer {
                    this.choosing.error = Some(client_core::refusals::account_choice("change the default", &e));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
