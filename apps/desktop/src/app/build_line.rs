use std::sync::Arc;

use gpui_kit::App;
use protocol::client::updates::{UpdateAttempt, UpdateOutcome, UpdateStatus};
use protocol::model::Rev;

use super::AppView;
use super::updating_hub::HubUpdateAsk;

impl AppView {
    pub fn build_line(&self, cx: &App) -> BuildLine {
        let restarting = self.restarting_pid.and_then(|_| self.hub_version());
        // During reconnect the sidebar shows only an update the hub has already confirmed.
        let offer = self.is_connected().then(|| self.hub_update_offer()).flatten();
        BuildLine::new(self.hub.build_version, restarting, crate::updates::ready(cx), offer)
    }

    pub(super) fn hub_update_offer(&self) -> Option<Updating> {
        self.service_update()?.offer
    }

    pub(super) fn service_update(&self) -> Option<ServiceUpdate> {
        let status = self.updates.updates()?;
        let hub = self.linked.hub_version();
        let restarting =
            self.preparing_restart() || matches!(self.update_question, Some(super::UpdateQuestion::Restart { .. }));
        let offer = hub_update((!restarting).then_some(hub.as_str()), &status, self.hub_update_asked.as_ref());
        Some(ServiceUpdate { status, offer })
    }
}

#[derive(Clone)]
pub(crate) struct ServiceUpdate {
    pub(crate) status: Arc<UpdateStatus>,
    pub(crate) offer: Option<Updating>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildLine {
    pub app: String,
    pub update: Option<Updating>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Updating {
    /// Installs when the app restarts or quits.
    Ready { next: String },
    /// The app restarts the older `hub` once its work is done, or sooner if asked.
    Finishing { hub: String },
    /// The service hub's active update takes precedence over a later offer.
    Hub { hub: String, next: String, rev: Rev, updating: bool, problem: Option<String> },
}

impl BuildLine {
    /// Keep an active hub update visible even if the app finishes downloading its own update.
    fn new(app: &str, restarting: Option<String>, ready: Option<&str>, service: Option<Updating>) -> Self {
        let update = match (ready, restarting) {
            _ if matches!(service, Some(Updating::Hub { updating: true, .. })) => service,
            (Some(next), _) => Some(Updating::Ready { next: next.to_string() }),
            (None, Some(hub)) if hub != app => Some(Updating::Finishing { hub }),
            (None, _) => service,
        };
        Self { app: app.to_string(), update }
    }
}

/// Only the hub knows when a download starts and which release it chose.
fn hub_update(hub: Option<&str>, found: &UpdateStatus, asked: Option<&HubUpdateAsk>) -> Option<Updating> {
    let hub = hub?;
    let answer = match asked {
        Some(HubUpdateAsk::Answer { rev, answer }) if *rev == found.through => Some(answer),
        Some(HubUpdateAsk::Pending { .. } | HubUpdateAsk::Answer { .. }) | None => None,
    };
    let (confirmed, refused) = match answer {
        Some(UpdateOutcome::Updating { to }) => (Some(to.as_str()), None),
        Some(UpdateOutcome::Unavailable { reason }) => (None, Some(reason)),
        Some(UpdateOutcome::Current) | None => (None, None),
    };
    let under_way = match &found.attempt {
        Some(UpdateAttempt::UnderWay { to }) => Some(to.as_str()),
        Some(UpdateAttempt::Failed { .. } | UpdateAttempt::Unknown) | None => confirmed,
    };
    let next = under_way.or(found.check.offered())?.to_string();
    let failed = match &found.attempt {
        Some(UpdateAttempt::Failed { to, why }) if *to == next => Some(why),
        Some(_) | None => None,
    };
    let updating = under_way.is_some();
    let problem = if updating { None } else { refused.or(failed).cloned() };
    Some(Updating::Hub { hub: hub.to_string(), next, rev: found.through, updating, problem })
}

#[cfg(test)]
mod tests {
    use protocol::client::updates::{Check, Reading};

    use super::*;

    fn line(update: Option<Updating>) -> BuildLine {
        BuildLine { app: "abc".to_string(), update }
    }

    #[test]
    fn finishing_shows_only_while_the_app_is_restarting_an_older_hub_and_has_no_download_ready() {
        let restarting = |hub: &str, ready| BuildLine::new("abc", Some(hub.to_string()), ready, None);

        assert_eq!(restarting("abc", None), line(None));
        assert_eq!(restarting("def", None), line(Some(Updating::Finishing { hub: "def".to_string() })));
        assert_eq!(restarting("def", Some("ghi")), line(Some(Updating::Ready { next: "ghi".to_string() })));
    }

    fn found(version: Option<&str>, attempt: Option<UpdateAttempt>, rev: u64) -> UpdateStatus {
        let check = Check::Checked(Reading { at_ms: 1, version: version.map(str::to_owned) });
        UpdateStatus { through: Rev::new(rev), check, attempt, channel: None, ahead: None }
    }

    fn hub(next: &str, updating: bool, problem: Option<&str>, rev: u64) -> Updating {
        let (hub, next, problem) = ("def".to_string(), next.to_string(), problem.map(str::to_string));
        Updating::Hub { hub, next, rev: Rev::new(rev), updating, problem }
    }

    fn line_with(downloaded: Option<&str>, found: &UpdateStatus, asked: Option<&HubUpdateAsk>) -> BuildLine {
        let service = hub_update(Some("def"), found, asked);
        BuildLine::new("abc", None, downloaded, service)
    }

    #[test]
    fn an_active_hub_update_stays_visible_when_the_app_update_is_ready() {
        let under_way = Some(UpdateAttempt::UnderWay { to: "ghi".to_string() });

        assert_eq!(line_with(None, &found(Some("ghi"), None, 1), None), line(Some(hub("ghi", false, None, 1))));
        assert_eq!(
            line_with(Some("jkl"), &found(Some("ghi"), under_way, 1), None),
            line(Some(hub("ghi", true, None, 1)))
        );
        let ready = Some(Updating::Ready { next: "jkl".to_string() });
        assert_eq!(line_with(Some("jkl"), &found(Some("ghi"), None, 1), None), line(ready));
        assert_eq!(line_with(None, &found(None, None, 1), None), line(None), "nothing newer");
        let status = found(Some("ghi"), None, 1);
        assert_eq!(hub_update(None, &status, None), None, "not connected");
    }

    #[test]
    fn only_the_hub_can_say_an_update_is_under_way() {
        let feedback = |answer| HubUpdateAsk::Answer { rev: Rev::new(2), answer };
        let refused = feedback(UpdateOutcome::Unavailable { reason: "busy".into() });
        let accepted = feedback(UpdateOutcome::Updating { to: "jkl".into() });
        let current = feedback(UpdateOutcome::Current);
        let failed = || Some(UpdateAttempt::Failed { to: "ghi".to_string(), why: "offline".to_string() });
        let offer = found(Some("ghi"), None, 2);
        assert_eq!(line_with(None, &offer, Some(&accepted)), line(Some(hub("jkl", true, None, 2))));
        assert_eq!(line_with(None, &offer, Some(&current)), line(Some(hub("ghi", false, None, 2))));
        assert_eq!(
            line_with(None, &found(Some("ghi"), failed(), 3), Some(&accepted)),
            line(Some(hub("ghi", false, Some("offline"), 3)))
        );

        let was_refused = line_with(None, &found(Some("ghi"), None, 2), Some(&refused));
        let other = |attempt| line_with(None, &found(Some("jkl"), attempt, 3), Some(&refused));
        let under_way = Some(UpdateAttempt::UnderWay { to: "ghi".to_string() });

        assert_eq!(was_refused, line(Some(hub("ghi", false, Some("busy"), 2))));
        let offered = line(Some(hub("jkl", false, None, 3)));
        assert_eq!(other(None), offered);
        assert_eq!(other(under_way), line(Some(hub("ghi", true, None, 3))));
        assert_eq!(other(failed()), offered);
    }
}
