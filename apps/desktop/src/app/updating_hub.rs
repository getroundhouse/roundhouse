use gpui_kit::Context;
use protocol::client::admin::HubUpdateTo;
use protocol::model::Rev;

use super::{AppView, UpdateTarget, Updating};

/// A local request belongs to the connection and revision on which the person confirmed the offer.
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
        if target != *shown {
            return;
        }
        let request = HubUpdateTo { version: target.version.clone() };
        let Some(asking) = self.linked.ask_on(target.round, request) else { return };
        let asked = HubUpdateAsk { target, rev, refused: None };
        self.hub_update_asked = Some(asked.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let Err(error) = asking.recv().await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.linked.round() == asked.target.round && this.hub_update_asked.as_ref() == Some(&asked) {
                    this.hub_update_asked =
                        Some(HubUpdateAsk { refused: Some(client_core::refusals::reason(&error)), ..asked });
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
