use client_core::Round;
use gpui_kit::Context;
use protocol::client::updates::{HubUpdatesClient, UpdateAttempt, UpdateOutcome};
use protocol::model::Rev;

use super::{AppView, Linking, UpdateTarget, Updating};

/// The hub can confirm the selected release before the status watch catches up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HubUpdateAsk {
    pub(super) round: Round,
    pub(super) rev: Rev,
    pub(super) answer: Option<UpdateOutcome>,
}

impl AppView {
    /// The last complete report can explain a disconnect even once it is too old to authorize an update.
    pub(super) fn hub_was_updating(&self) -> bool {
        let status = self.updates.current().ok().flatten().map(|s| s.value);
        if self.restarting_pid.is_some() {
            return true;
        }
        if status.as_ref().is_some_and(|s| matches!(s.attempt, Some(UpdateAttempt::UnderWay { .. }))) {
            return true;
        }
        self.hub_update_asked.as_ref().is_some_and(|ask| {
            matches!(ask.answer, Some(UpdateOutcome::Updating { .. }))
                && !status
                    .is_some_and(|s| s.through > ask.rev && matches!(s.attempt, Some(UpdateAttempt::Failed { .. })))
        })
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

    /// A click can arrive after the displayed offer changed or the connection was replaced.
    pub(crate) fn update_hub(&mut self, shown: &UpdateTarget, cx: &mut Context<Self>) {
        let Some(Updating::Hub { target, rev, updating: false, .. }) = self.build_line(cx).update else { return };
        if target.round != shown.round
            || self.hub_update_asked.as_ref().is_some_and(|ask| ask.round == shown.round && ask.answer.is_none())
        {
            return;
        }
        let asking = self.linked.send_on(shown.round, |api: HubUpdatesClient| api.update());
        let asked = HubUpdateAsk { round: target.round, rev, answer: None };
        self.hub_update_asked = Some(asked.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = asking.await;
            let _ = this.update(cx, |this, cx| {
                if this.linked.round() == asked.round && this.hub_update_asked.as_ref() == Some(&asked) {
                    let answer = result.unwrap_or_else(|error| UpdateOutcome::Unavailable {
                        reason: client_core::refusals::reason(&error.into()),
                    });
                    this.hub_update_asked = Some(HubUpdateAsk { answer: Some(answer), ..asked });
                    if !this.is_connected() {
                        this.progress.updating |= this.hub_was_updating();
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
