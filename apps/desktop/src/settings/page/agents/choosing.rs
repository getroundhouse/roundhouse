//! A pending request is local UI state; the selected account comes only from the hub record.

use client_core::refusals;
use gpui_kit::{Context, Task};
use protocol::client::accounts::AgentAccountsClient;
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
        let choosing = asking.hub.send(|api: AgentAccountsClient| api.set_default(agent, choice));
        self.choosing.pending = Some(cx.spawn(async move |this, cx| {
            let error = refusals::worded("change the default", choosing.await).err();
            let _ = this.update(cx, |this, cx| {
                this.choosing = Choosing { pending: None, error };
                cx.notify();
            });
        }));
        cx.notify();
    }
}
