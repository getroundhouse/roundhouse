use gpui_kit::{Context, Task};
use protocol::client::updates::{HubUpdatesClient, UpdateAttempt, UpdateOutcome};
use protocol::model::Rev;

use super::{AppView, Linking, Updating};

/// The hub can confirm the selected release before the status watch catches up.
pub(super) enum HubUpdateAsk {
    Pending { _observer: Task<()> },
    Answer { rev: Rev, answer: UpdateOutcome },
}

impl AppView {
    /// The last complete report can explain a disconnect when the watch has stopped.
    pub(super) fn hub_was_updating(&self) -> bool {
        let status = self.updates.current().ok().flatten().map(|s| s.value);
        if self.restarting_pid.is_some() {
            return true;
        }
        if status.as_ref().is_some_and(|s| matches!(s.attempt, Some(UpdateAttempt::UnderWay { .. }))) {
            return true;
        }
        matches!(&self.hub_update_asked, Some(HubUpdateAsk::Answer { rev, answer: UpdateOutcome::Updating { .. } })
            if status.is_none_or(|s| s.through <= *rev))
    }

    pub(crate) fn reconnecting_after_update(&self) -> bool {
        matches!(self.linking, Linking::Connecting) && self.progress.updating
    }

    pub(crate) fn hub_progress(&self, cx: &gpui_kit::App) -> Option<&'static str> {
        match self.linking {
            Linking::Connecting if self.preparing_restart() => None,
            Linking::Connecting if self.progress.updating => Some("Updating"),
            Linking::Connecting if self.progress.opened => Some("Reconnecting"),
            Linking::Connecting => Some("Connecting"),
            Linking::Ready if matches!(self.build_line(cx).update, Some(Updating::Hub { updating: true, .. })) => {
                Some("Updating")
            }
            Linking::Ready | Linking::Failed(_) | Linking::Stopped(_) => None,
        }
    }

    pub(crate) fn update_hub(&mut self, cx: &mut Context<Self>) {
        let Some(Updating::Hub { rev, updating: false, .. }) = self.build_line(cx).update else { return };
        if matches!(self.hub_update_asked, Some(HubUpdateAsk::Pending { .. })) {
            return;
        }
        let asking =
            self.linked.client::<HubUpdatesClient>().update().enqueue().unwrap_or_else(rrpc::CommandReply::failed);
        let observer = cx.spawn(async move |this, cx| {
            let answer = asking.await.unwrap_or_else(|error| UpdateOutcome::Unavailable {
                reason: client_core::refusals::reason(&error.into()),
            });
            let _ = this.update(cx, |this, cx| {
                this.hub_update_asked = Some(HubUpdateAsk::Answer { rev, answer });
                cx.notify();
            });
        });
        self.hub_update_asked = Some(HubUpdateAsk::Pending { _observer: observer });
        cx.notify();
    }
}
