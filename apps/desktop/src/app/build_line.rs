use client_core::Round;
use gpui_kit::App;
use protocol::client::updates::{UpdateAttempt, UpdateOutcome, UpdateStatus};
use protocol::event::AgentTask;
use protocol::model::{Rev, SessionStatus};

use super::AppView;
use super::updating_hub::HubUpdateAsk;

impl AppView {
    pub fn build_line(&self, cx: &App) -> BuildLine {
        let round = self.linked.round();
        let hub = self.is_connected().then(|| self.linked.hub_version());
        // As the hub counts them, from what the sidebar already has, so it's current without asking.
        let holding = self.restartable_hub.map(|older| {
            let chats = self.records.every_session().map(|s| (s.status, s.background_tasks.as_slice()));
            let terminals = self.records.workspaces().iter().map(|w| self.records.terminals(&w.id).len());
            Holding::of(older.restarting, chats, terminals.sum())
        });
        let ready = crate::updates::ready(cx);
        let restarting =
            self.preparing_restart() || matches!(self.update_question, Some(super::UpdateQuestion::Restart { .. }));
        let status = if restarting { None } else { self.updates.updates() };
        BuildLine::new(
            self.hub.build_version,
            hub.as_deref(),
            holding.is_some(),
            holding.unwrap_or_default(),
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
    Finishing { hub: String, agents: Agents, terminals: usize },
    /// The service hub's active update takes precedence over a later offer.
    Hub { hub: String, target: UpdateTarget, rev: Rev, updating: bool, problem: Option<String> },
}

/// Apart, since an update that waits on an agent that's waiting on you never finishes by itself, and the card has to
/// say so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    /// Including work left in the background, so they finish by themselves.
    pub working: usize,
    /// They only finish after someone gives an answer or an approval.
    pub waiting_on_you: usize,
}

impl Agents {
    /// One that only waits on its pull request isn't counted, since the next hub keeps the wait.
    pub(super) fn of<'a>(chats: impl IntoIterator<Item = (SessionStatus, &'a [AgentTask])>) -> Self {
        let mut agents = Self::default();
        for (status, _) in chats.into_iter().filter(|(status, background)| status.counts_as_running(background)) {
            match status {
                SessionStatus::Running | SessionStatus::Background => agents.working += 1,
                SessionStatus::WaitingApproval => agents.waiting_on_you += 1,
                SessionStatus::Idle | SessionStatus::Interrupted | SessionStatus::Unknown => {}
            }
        }
        agents
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Holding {
    pub(super) agents: Agents,
    pub(super) terminals: usize,
}

impl Holding {
    /// Nothing on one `restarting`, which keeps its workers, so it stops none of its agents and ends no terminal.
    pub(super) fn of<'a>(
        restarting: bool,
        chats: impl IntoIterator<Item = (SessionStatus, &'a [AgentTask])>,
        terminals: usize,
    ) -> Self {
        if restarting { Self::default() } else { Self { agents: Agents::of(chats), terminals } }
    }
}

impl BuildLine {
    /// Keep an active hub update visible even if the app finishes downloading its own update.
    pub(super) fn new(
        app: &str,
        hub: Option<&str>,
        may_restart: bool,
        holding: Holding,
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
            (None, Some(hub)) if may_restart => {
                let Holding { agents, terminals } = holding;
                Some(Updating::Finishing { hub, agents, terminals })
            }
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
    use SessionStatus::{Background, Idle, Interrupted, Running, Unknown, WaitingApproval};
    use protocol::client::updates::{Check, Reading};
    use protocol::event::TaskKind;

    use super::*;

    const NONE: Agents = Agents { working: 0, waiting_on_you: 0 };
    const NOTHING: Holding = Holding { agents: NONE, terminals: 0 };

    fn line(other_hub: Option<&str>, update: Option<Updating>) -> BuildLine {
        BuildLine { app: "abc".to_string(), other_hub: other_hub.map(str::to_string), update }
    }

    fn ready() -> Updating {
        Updating::Ready { next: "ghi".to_string() }
    }

    /// A case of the line for an app that's `abc`: the hub it's connected to, whether it may restart that hub, what
    /// holds that up, an update downloaded, and what the line says.
    type Case = (&'static str, Option<&'static str>, bool, Holding, Option<&'static str>, BuildLine);

    fn lines() -> [Case; 6] {
        let agents = Agents { working: 2, waiting_on_you: 1 };
        let held = Holding { agents, terminals: 3 };
        let finishing = line(None, Some(Updating::Finishing { hub: "def".to_string(), agents, terminals: 3 }));
        let under_the_card = line(Some("def"), Some(ready()));
        [
            ("the same build is only named once", Some("abc"), true, NOTHING, None, line(None, None)),
            ("with no connection there's nothing to compare", None, true, NOTHING, None, line(None, None)),
            ("an older hub it may restart is finishing the update", Some("def"), true, held, None, finishing),
            ("a hub it leaves alone is named", Some("def"), false, NOTHING, None, line(Some("def"), None)),
            ("a downloaded update comes first", Some("def"), true, NOTHING, Some("ghi"), line(None, Some(ready()))),
            // The card is over the build line, which still says which hub it is.
            ("a hub it leaves alone, and an update", Some("def"), false, NOTHING, Some("ghi"), under_the_card),
        ]
    }

    #[test]
    fn the_line_names_the_hub_only_when_its_another_the_app_leaves_alone_and_says_where_an_update_has_got_to() {
        for (name, hub, may_restart, holding, downloaded, want) in lines() {
            assert_eq!(BuildLine::new("abc", hub, may_restart, holding, downloaded, None, None), want, "{name}");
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
        BuildLine::new("abc", Some("def"), false, NOTHING, downloaded, Some((found, Round::default())), asked)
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
        let unconnected = BuildLine::new("abc", None, false, NOTHING, None, Some((&status, Round::default())), None);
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

    fn task(kind: TaskKind) -> AgentTask {
        AgentTask::new("t", kind)
    }

    #[test]
    fn an_agent_waiting_on_you_is_counted_apart_from_those_working() {
        let command = [task(TaskKind::Command)];
        let statuses = [Running, WaitingApproval, Background, Idle, WaitingApproval, Interrupted, Unknown];

        let agents = Agents::of(statuses.into_iter().map(|status| (status, &command[..])));

        assert_eq!(agents, Agents { working: 2, waiting_on_you: 2 });
    }

    #[test]
    fn the_agents_counted_are_the_ones_the_hub_counts_as_running() {
        let (command, wait) = ([task(TaskKind::Command)], [task(TaskKind::Wait)]);
        for status in [Running, WaitingApproval, Background, Idle, Interrupted, Unknown] {
            for background in [&command[..], &wait[..]] {
                let counted = Agents::of([(status, background)]) != NONE;
                assert_eq!(counted, status.counts_as_running(background), "{status:?} {background:?}");
            }
        }
        assert_eq!(Agents::of([(Background, &wait[..])]), NONE);
    }

    #[test]
    fn an_update_waits_on_no_agent_or_terminal_of_an_older_hub_restarting() {
        let command = [task(TaskKind::Command)];
        let chats = [(Running, &[][..]), (WaitingApproval, &[][..]), (Background, &command[..])];
        assert_eq!(Holding::of(true, chats, 2), NOTHING);
        let agents = Agents { working: 2, waiting_on_you: 1 };
        assert_eq!(Holding::of(false, chats, 2), Holding { agents, terminals: 2 });
    }
}
