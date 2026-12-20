use client_core::Round;
use gpui_kit::App;
use protocol::client::updates::{UpdateAttempt, UpdateOutcome, UpdateStatus};
use protocol::model::Rev;

use super::AppView;
use super::updating_hub::HubUpdateAsk;

impl AppView {
    pub fn build_line(&self, cx: &App) -> BuildLine {
        let round = self.linked.round();
        let hub = self.is_connected().then(|| self.linked.hub_version());
        let ready = crate::updates::ready(cx);
        let restarting =
            self.preparing_restart() || matches!(self.update_question, Some(super::UpdateQuestion::Restart { .. }));
        let status = if restarting { None } else { self.updates.updates() };
        BuildLine::new(
            self.hub.build_version,
            hub.as_deref(),
            self.restarting_pid.is_some(),
            ready,
            status.as_deref().map(|s| (s, round)),
            self.hub_update_asked.as_ref(),
        )
    }
}

/// One build is all most people need to know about, so the hub only comes up when it isn't the app's build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildLine {
    pub app: String,
    /// When it's another that the app leaves alone: one someone started themselves, or a newer one.
    pub other_hub: Option<String>,
    pub update: Option<Updating>,
}

/// A choice made on one connection cannot authorize an update on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateTarget {
    pub version: String,
    pub round: Round,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Updating {
    /// Installs when the app restarts or quits.
    Ready { next: String },
    /// The app restarts the older `hub` once its work is done, or sooner if asked.
    Finishing { hub: String },
    /// The service hub's active update takes precedence over a later offer.
    Hub { hub: String, target: UpdateTarget, rev: Rev, updating: bool, problem: Option<String> },
}

impl BuildLine {
    /// Keep an active hub update visible even if the app finishes downloading its own update.
    pub(super) fn new(
        app: &str,
        hub: Option<&str>,
        may_restart: bool,
        ready: Option<&str>,
        status: Option<(&UpdateStatus, Round)>,
        asked: Option<&HubUpdateAsk>,
    ) -> Self {
        let another = hub.filter(|hub| *hub != app).map(str::to_string);
        let other_hub = another.clone().filter(|_| !may_restart);
        let service = hub.and_then(|hub| hub_update(hub, status?, asked));
        let update = match (ready, another) {
            _ if matches!(service, Some(Updating::Hub { updating: true, .. })) => service,
            (Some(next), _) => Some(Updating::Ready { next: next.to_string() }),
            (None, Some(hub)) if may_restart => Some(Updating::Finishing { hub }),
            (None, _) => service,
        };
        Self { app: app.to_string(), other_hub, update }
    }
}

/// Only the hub knows when a download starts and which release it chose.
fn hub_update(hub: &str, (found, round): (&UpdateStatus, Round), asked: Option<&HubUpdateAsk>) -> Option<Updating> {
    let answer = asked.filter(|ask| ask.round == round && ask.rev == found.through).and_then(|ask| ask.answer.as_ref());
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
    let target = UpdateTarget { version: next, round };
    let updating = under_way.is_some();
    let problem = if updating { None } else { refused.or(failed).cloned() };
    Some(Updating::Hub { hub: hub.to_string(), target, rev: found.through, updating, problem })
}

#[cfg(test)]
mod tests {
    use protocol::client::updates::{Check, Reading};

    use super::*;

    fn line(other_hub: Option<&str>, update: Option<Updating>) -> BuildLine {
        BuildLine { app: "abc".to_string(), other_hub: other_hub.map(str::to_string), update }
    }

    fn ready() -> Updating {
        Updating::Ready { next: "ghi".to_string() }
    }

    /// A case of the line for an app that's `abc`: the hub it's connected to, whether it may restart that hub, an
    /// update downloaded, and what the line says.
    type Case = (&'static str, Option<&'static str>, bool, Option<&'static str>, BuildLine);

    fn lines() -> [Case; 6] {
        let finishing = line(None, Some(Updating::Finishing { hub: "def".to_string() }));
        let under_the_card = line(Some("def"), Some(ready()));
        [
            ("the same build is only named once", Some("abc"), true, None, line(None, None)),
            ("with no connection there's nothing to compare", None, true, None, line(None, None)),
            ("an older hub it may restart is finishing the update", Some("def"), true, None, finishing),
            ("a hub it leaves alone is named", Some("def"), false, None, line(Some("def"), None)),
            ("a downloaded update comes first", Some("def"), true, Some("ghi"), line(None, Some(ready()))),
            // The card is over the build line, which still says which hub it is.
            ("a hub it leaves alone, and an update", Some("def"), false, Some("ghi"), under_the_card),
        ]
    }

    #[test]
    fn the_line_names_the_hub_only_when_its_another_the_app_leaves_alone_and_says_where_an_update_has_got_to() {
        for (name, hub, may_restart, downloaded, want) in lines() {
            assert_eq!(BuildLine::new("abc", hub, may_restart, downloaded, None, None), want, "{name}");
        }
    }

    fn found(version: Option<&str>, attempt: Option<UpdateAttempt>, rev: u64) -> UpdateStatus {
        let check = Check::Checked(Reading { at_ms: 1, version: version.map(str::to_owned) });
        UpdateStatus { through: Rev::new(rev), check, attempt }
    }

    fn hub(next: &str, updating: bool, problem: Option<&str>, rev: u64) -> Updating {
        let (hub, next, problem) = ("def".to_string(), next.to_string(), problem.map(str::to_string));
        Updating::Hub {
            hub,
            target: UpdateTarget { version: next, round: Round::default() },
            rev: Rev::new(rev),
            updating,
            problem,
        }
    }

    fn line_with(downloaded: Option<&str>, found: &UpdateStatus, asked: Option<&HubUpdateAsk>) -> BuildLine {
        BuildLine::new("abc", Some("def"), false, downloaded, Some((found, Round::default())), asked)
    }

    #[test]
    fn an_active_hub_update_stays_visible_when_the_app_update_is_ready() {
        let under_way = Some(UpdateAttempt::UnderWay { to: "ghi".to_string() });

        assert_eq!(
            line_with(None, &found(Some("ghi"), None, 1), None),
            line(Some("def"), Some(hub("ghi", false, None, 1)))
        );
        assert_eq!(
            line_with(Some("jkl"), &found(Some("ghi"), under_way, 1), None),
            line(Some("def"), Some(hub("ghi", true, None, 1)))
        );
        let ready = Some(Updating::Ready { next: "jkl".to_string() });
        assert_eq!(line_with(Some("jkl"), &found(Some("ghi"), None, 1), None), line(Some("def"), ready));
        assert_eq!(line_with(None, &found(None, None, 1), None), line(Some("def"), None), "nothing newer");
        let status = found(Some("ghi"), None, 1);
        let unconnected = BuildLine::new("abc", None, false, None, Some((&status, Round::default())), None);
        assert_eq!(unconnected, line(None, None));
    }

    #[test]
    fn only_the_hub_can_say_an_update_is_under_way() {
        let asked = HubUpdateAsk { round: Round::default(), rev: Rev::new(2), answer: None };
        let refused =
            HubUpdateAsk { answer: Some(UpdateOutcome::Unavailable { reason: "busy".into() }), ..asked.clone() };
        let failed = || Some(UpdateAttempt::Failed { to: "ghi".to_string(), why: "offline".to_string() });

        let accepted = HubUpdateAsk { answer: Some(UpdateOutcome::Updating { to: "jkl".into() }), ..asked.clone() };
        let current = HubUpdateAsk { answer: Some(UpdateOutcome::Current), ..asked.clone() };
        let offer = found(Some("ghi"), None, 2);
        assert_eq!(line_with(None, &offer, Some(&accepted)), line(Some("def"), Some(hub("jkl", true, None, 2))));
        assert_eq!(line_with(None, &offer, Some(&current)), line(Some("def"), Some(hub("ghi", false, None, 2))));
        assert_eq!(
            line_with(None, &found(Some("ghi"), failed(), 3), Some(&accepted)),
            line(Some("def"), Some(hub("ghi", false, Some("offline"), 3)))
        );

        let asking = line_with(None, &found(Some("ghi"), None, 2), Some(&asked));
        let failed_before = line_with(None, &found(Some("ghi"), failed(), 2), Some(&asked));
        let failed_since = line_with(None, &found(Some("ghi"), failed(), 3), Some(&asked));
        let never_asked = line_with(None, &found(Some("ghi"), failed(), 3), None);
        let was_refused = line_with(None, &found(Some("ghi"), None, 2), Some(&refused));
        let other = |attempt| line_with(None, &found(Some("jkl"), attempt, 3), Some(&refused));
        let under_way = Some(UpdateAttempt::UnderWay { to: "ghi".to_string() });

        assert_eq!(asking, line(Some("def"), Some(hub("ghi", false, None, 2))));
        assert_eq!(failed_before, line(Some("def"), Some(hub("ghi", false, Some("offline"), 2))));
        assert_eq!(failed_since, line(Some("def"), Some(hub("ghi", false, Some("offline"), 3))));
        assert_eq!(never_asked, line(Some("def"), Some(hub("ghi", false, Some("offline"), 3))));
        assert_eq!(was_refused, line(Some("def"), Some(hub("ghi", false, Some("busy"), 2))));
        let offered = line(Some("def"), Some(hub("jkl", false, None, 3)));
        assert_eq!(other(None), offered);
        assert_eq!(other(under_way), line(Some("def"), Some(hub("ghi", true, None, 3))));
        assert_eq!(other(failed()), offered);
    }
}
