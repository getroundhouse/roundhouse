use client_core::records::Snapshot;
use gpui_kit::App;
use protocol::event::AgentTask;
use protocol::model::{SessionStatus, UpdateAttempt};

use super::AppView;
use super::updating_hub::HubUpdateAsk;

impl AppView {
    pub fn build_line(&self, cx: &App) -> BuildLine {
        let hub = self.is_connected().then(|| self.linked.hub_version());
        // As the hub counts them, from what the sidebar already has, so it's current without asking.
        let restarting = self.restartable_hub.is_some_and(|older| older.restarting);
        let chats = self.records.every_session().map(|s| (s.status, s.background_tasks.as_slice()));
        let terminals = self.records.workspaces().iter().map(|workspace| self.records.terminals(&workspace.id).len());
        let holding = Holding::of(restarting, chats, terminals.sum());
        let may_restart = self.restartable_hub.is_some();
        let ready = crate::updates::ready(cx);
        let (records, asked) = (&self.records, self.hub_update_asked.as_ref());
        BuildLine::new(self.hub.build_version, hub.as_deref(), may_restart, holding, ready, records, asked)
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Updating {
    /// Installs when the app restarts or quits.
    Ready { next: String },
    /// The app restarts the older `hub` once its work is done, or sooner if asked.
    Finishing { hub: String, agents: Agents, terminals: usize },
    /// The hub is installed as a service and has found `next`. `problem` is why the last update to it didn't go ahead.
    Hub { hub: String, next: String, updating: bool, problem: Option<String> },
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
    /// A downloaded update comes first, since it's what installs, and the app's own update finishing next, since it's
    /// under way.
    pub(super) fn new(
        app: &str,
        hub: Option<&str>,
        may_restart: bool,
        holding: Holding,
        ready: Option<&str>,
        records: &Snapshot,
        asked: Option<&HubUpdateAsk>,
    ) -> Self {
        let another = hub.filter(|hub| *hub != app).map(str::to_string);
        let other_hub = another.clone().filter(|_| !may_restart);
        let update = match (ready, another) {
            (Some(next), _) => Some(Updating::Ready { next: next.to_string() }),
            (None, Some(hub)) if may_restart => {
                let Holding { agents, terminals } = holding;
                Some(Updating::Finishing { hub, agents, terminals })
            }
            (None, _) => hub.and_then(|hub| hub_update(hub, records, asked)),
        };
        Self { app: app.to_string(), other_hub, update }
    }
}

/// It's updating from when the app asks, until the hub says the update it took failed, or refuses.
fn hub_update(hub: &str, records: &Snapshot, asked: Option<&HubUpdateAsk>) -> Option<Updating> {
    let found = records.hub_update()?;
    let under_way = match &found.attempt {
        Some(UpdateAttempt::UnderWay { to }) => Some(to.as_str()),
        Some(UpdateAttempt::Failed { .. } | UpdateAttempt::Unknown) | None => None,
    };
    let next = under_way.or(records.release_offered())?.to_string();
    let failed = match &found.attempt {
        Some(UpdateAttempt::Failed { to, why }) if *to == next => Some(why),
        Some(_) | None => None,
    };
    let (asking, refused) = match asked {
        // A failure the hub recorded before the app asked is of the update before.
        Some(HubUpdateAsk::Asked { next: asked, rev }) if *asked == next => {
            (failed.is_none() || found.rev <= *rev, None)
        }
        Some(HubUpdateAsk::Refused { next: asked, why }) if *asked == next => (false, Some(why.clone())),
        Some(_) | None => (false, None),
    };
    let updating = under_way.is_some() || asking;
    let problem = if updating { None } else { refused.or_else(|| failed.cloned()) };
    Some(Updating::Hub { hub: hub.to_string(), next, updating, problem })
}

#[cfg(test)]
mod tests {
    use SessionStatus::{Background, Idle, Interrupted, Running, Unknown, WaitingApproval};
    use client_core::records::HubRecords;
    use protocol::event::TaskKind;
    use protocol::fixtures::observed;
    use protocol::model::{HubUpdate, Observation, Records, Rev};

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

    #[spec_link::spec(
        "updates/build-line.md",
        "the-build-line-at-the-bottom-of-the-sidebar-says-which-version-of-the-app-is-running"
    )]
    #[spec_link::spec(
        "updates/build-line.md",
        "a-hub-on-another-version-that-the-app-leaves-alone-is-named-beside-the-app-s-version"
    )]
    #[test]
    fn the_line_names_the_hub_only_when_its_another_the_app_leaves_alone_and_says_where_an_update_has_got_to() {
        for (name, hub, may_restart, holding, downloaded, want) in lines() {
            let records = HubRecords::default().snapshot();
            assert_eq!(BuildLine::new("abc", hub, may_restart, holding, downloaded, &records, None), want, "{name}");
        }
    }

    /// Its record of an update in `attempt` at `rev`, and the release the feed offers, `version`, if one is newer.
    type Found = (HubUpdate, Observation);

    fn found(version: Option<&str>, attempt: Option<UpdateAttempt>, rev: u64) -> Found {
        let update = HubUpdate { looked_at_ms: 1, problem: None, attempt, rev: Rev::new(rev) };
        (update, observed::release_offered(version))
    }

    fn hub(next: &str, updating: bool, problem: Option<&str>) -> Updating {
        let (hub, next, problem) = ("def".to_string(), next.to_string(), problem.map(str::to_string));
        Updating::Hub { hub, next, updating, problem }
    }

    fn holding((update, offered): &Found) -> Snapshot {
        let mut held = HubRecords::default();
        let observations = vec![offered.clone()];
        held.apply_list(Records {
            hub_update: Some(update.clone()),
            observations,
            rev: update.rev,
            ..Records::default()
        });
        held.snapshot()
    }

    fn line_with(downloaded: Option<&str>, found: &Found, asked: Option<&HubUpdateAsk>) -> BuildLine {
        BuildLine::new("abc", Some("def"), false, NOTHING, downloaded, &holding(found), asked)
    }

    #[spec_link::spec(
        "updates/updating-a-hub.md",
        "the-app-shows-the-hub-s-update-as-a-card-at-the-bottom-of-the-sidebar-as-it-shows-the-app-s-update"
    )]
    #[test]
    fn a_hub_s_update_shows_after_the_app_s_update_and_says_when_it_s_updating() {
        let under_way = Some(UpdateAttempt::UnderWay { to: "ghi".to_string() });

        assert_eq!(
            line_with(None, &found(Some("ghi"), None, 1), None),
            line(Some("def"), Some(hub("ghi", false, None)))
        );
        assert_eq!(
            line_with(None, &found(Some("ghi"), under_way, 1), None),
            line(Some("def"), Some(hub("ghi", true, None)))
        );
        let ready = Some(Updating::Ready { next: "jkl".to_string() });
        assert_eq!(line_with(Some("jkl"), &found(Some("ghi"), None, 1), None), line(Some("def"), ready));
        assert_eq!(line_with(None, &found(None, None, 1), None), line(Some("def"), None), "nothing newer");
        let records = holding(&found(Some("ghi"), None, 1));
        let unconnected = BuildLine::new("abc", None, false, NOTHING, None, &records, None);
        assert_eq!(unconnected, line(None, None));
    }

    #[spec_link::spec("updates/updating-a-hub.md", "the-hub-downloads-the-release-checks-it-and-restarts-on-it")]
    #[spec_link::spec(
        "updates/updating-a-hub.md",
        "the-app-shows-the-hub-s-update-as-a-card-at-the-bottom-of-the-sidebar-as-it-shows-the-app-s-update"
    )]
    #[test]
    fn a_hub_s_update_the_app_asked_for_is_updating_until_it_s_refused_or_fails() {
        let asked = HubUpdateAsk::Asked { next: "ghi".to_string(), rev: Rev::new(2) };
        let refused = HubUpdateAsk::Refused { next: "ghi".to_string(), why: "busy".to_string() };
        let failed = || Some(UpdateAttempt::Failed { to: "ghi".to_string(), why: "offline".to_string() });

        let asking = line_with(None, &found(Some("ghi"), None, 2), Some(&asked));
        let failed_before = line_with(None, &found(Some("ghi"), failed(), 2), Some(&asked));
        let failed_since = line_with(None, &found(Some("ghi"), failed(), 3), Some(&asked));
        let never_asked = line_with(None, &found(Some("ghi"), failed(), 3), None);
        let was_refused = line_with(None, &found(Some("ghi"), None, 2), Some(&refused));
        let another_release = line_with(None, &found(Some("jkl"), None, 3), Some(&refused));

        assert_eq!(asking, line(Some("def"), Some(hub("ghi", true, None))));
        assert_eq!(failed_before, line(Some("def"), Some(hub("ghi", true, None))));
        assert_eq!(failed_since, line(Some("def"), Some(hub("ghi", false, Some("offline")))));
        assert_eq!(never_asked, line(Some("def"), Some(hub("ghi", false, Some("offline")))));
        assert_eq!(was_refused, line(Some("def"), Some(hub("ghi", false, Some("busy")))));
        assert_eq!(another_release, line(Some("def"), Some(hub("jkl", false, None))));
    }

    fn task(kind: TaskKind) -> AgentTask {
        AgentTask::new("t", kind)
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
    )]
    #[test]
    fn an_agent_waiting_on_you_is_counted_apart_from_those_working() {
        let command = [task(TaskKind::Command)];
        let statuses = [Running, WaitingApproval, Background, Idle, WaitingApproval, Interrupted, Unknown];

        let agents = Agents::of(statuses.into_iter().map(|status| (status, &command[..])));

        assert_eq!(agents, Agents { working: 2, waiting_on_you: 2 });
    }

    #[spec_link::spec(
        "updates/update-card.md",
        "a-hub-from-a-release-whose-agents-stop-when-it-restarts-waits-for-them-to-finish"
    )]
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

    #[spec_link::spec(
        "updates/update-card.md",
        "once-the-app-has-updated-the-card-says-finishing-update-only-while-its-hub-waits-to-restart"
    )]
    #[test]
    fn an_update_waits_on_no_agent_or_terminal_of_an_older_hub_restarting() {
        let command = [task(TaskKind::Command)];
        let chats = [(Running, &[][..]), (WaitingApproval, &[][..]), (Background, &command[..])];
        assert_eq!(Holding::of(true, chats, 2), NOTHING);
        let agents = Agents { working: 2, waiting_on_you: 1 };
        assert_eq!(Holding::of(false, chats, 2), Holding { agents, terminals: 2 });
    }
}
