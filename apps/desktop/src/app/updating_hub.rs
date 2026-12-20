use gpui_kit::Context;
use protocol::client::updates::UpdateOutcome;
use protocol::model::Rev;

use super::{AppView, UpdateTarget, Updating};

/// Keep a refusal only while the same reading is on screen.
/// Only the hub reports an admitted update's progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HubUpdateAsk {
    pub(super) target: UpdateTarget,
    pub(super) rev: Rev,
    pub(super) refused: Option<String>,
}

impl AppView {
    /// A click can arrive after the displayed offer changed or the connection was replaced.
    pub(crate) fn update_hub(&mut self, shown: &UpdateTarget, cx: &mut Context<Self>) {
        let Some(Updating::Hub { target, rev, updating: false, .. }) = self.build_line(cx).update else { return };
        if target.round != shown.round
            || self
                .hub_update_asked
                .as_ref()
                .is_some_and(|ask| ask.target.round == shown.round && ask.refused.is_none())
        {
            return;
        }
        let Some(asking) = self.linked.update_hub(shown.round) else { return };
        let asked = HubUpdateAsk { target, rev, refused: None };
        self.hub_update_asked = Some(asked.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let refusal = match asking.recv().await {
                Ok(UpdateOutcome::Updating { .. } | UpdateOutcome::Current) => None,
                Ok(UpdateOutcome::Unavailable { reason }) => Some(reason),
                Err(error) => Some(client_core::refusals::reason(&error)),
            };
            let _ = this.update(cx, |this, cx| {
                if this.linked.round() == asked.target.round && this.hub_update_asked.as_ref() == Some(&asked) {
                    this.hub_update_asked = refusal.map(|reason| HubUpdateAsk { refused: Some(reason), ..asked });
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
