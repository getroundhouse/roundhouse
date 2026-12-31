use client_ui::HubUpdate;
use gpui_kit::{App, Context, Task};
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

    /// The update the hub is making, and its release where the hub said which before it restarted.
    pub(crate) fn hub_update(&self, cx: &App) -> Option<(HubUpdate, Option<String>)> {
        let update = self.progress.hub_update(cx)?;
        let status = self.updates.current().ok().flatten().map(|s| s.value);
        let release = match status.as_ref().and_then(|status| status.attempt.as_ref()) {
            Some(UpdateAttempt::UnderWay { to }) => Some(to.clone()),
            Some(UpdateAttempt::Failed { .. } | UpdateAttempt::Unknown) | None => None,
        };
        Some((update, release))
    }

    pub(crate) fn update_hub(&mut self, cx: &mut Context<Self>) {
        let Some(Updating::Hub { rev, updating: false, .. }) = self.hub_update_offer() else { return };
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
