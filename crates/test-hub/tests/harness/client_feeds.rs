//! Multi-level [`RecordsFeed`] and [`Hub`] integration tests running against the real in-memory `hub::Hub` via
//! [`TestHub`].

use std::time::Duration;

use client_core::session_log::Row;
use client_core::{Hub, OpenSession, RecordsFeed, View};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, Ending, Level, LineCounts, MessageId, Observation, Observed,
    ReferenceAsk, ReplyPlace, Rev, SessionId, SessionStatus, SettledBy, SubagentId, SubagentStatus, WorkspaceId,
};
use test_hub::events::{subagent_ended, subagent_started};
use test_hub::{Following, TestHub};

const TIMEOUT: Duration = Duration::from_secs(10);

/// Each level that has a list says `n`. Passing `extra_repos` advances SQLite's monotonic revision before the
/// workspace, session, replies, and observations are seeded, without changing `elm` or `chat`'s IDs.
fn reconnect_hub(n: u32, extra_repos: usize) -> (TestHub, WorkspaceId, SessionId) {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let elm = hub.workspace(&project, "elm");
    let chat = hub.chat(&elm, SessionStatus::Idle, Vec::new());
    for i in 0..extra_repos {
        hub.project(&format!("extra-{i}"));
    }
    hub.update_workspace(&elm, |w| w.name = format!("elm {n}"));
    let lines = Observed::Current { value: LineCounts { added: n.into(), removed: 0 } };
    let changes = Observed::Current { value: ChangeSummary::new(format!("c{n}").into(), Vec::new()) };
    hub.observe(Observation::WorkspaceLines { workspace_id: elm.clone(), lines, rev: Rev::default() });
    hub.observe(Observation::WorkspaceChanges { workspace_id: elm.clone(), changes, rev: Rev::default() });
    hub.keep_reply_heard(
        &chat,
        &MessageId::from("msg-1"),
        Ending::Stopped { through: ReplyPlace { block: 0, through: n } },
        SettledBy::Device,
    );
    hub.add_reference(protocol::fixtures::issue("example/project", 12, &format!("Decide {n}")));
    (hub, elm, chat)
}

#[derive(Debug, PartialEq)]
struct Read {
    name: Option<String>,
    lines: Observed<LineCounts>,
    base: Option<String>,
    heard: Vec<Ending>,
    chip: Option<String>,
}

impl Read {
    fn of(feed: &RecordsFeed, elm: &WorkspaceId, chat: &SessionId, reference: &ReferenceAsk) -> Read {
        let snapshot = feed.snapshot();
        let base = match snapshot.workspace_changes(elm) {
            Some(Observed::Current { value } | Observed::AsOf { value, .. }) => Some(value.base_commit.to_string()),
            Some(Observed::NotKnown | Observed::Unknown) | None => None,
        };
        let chip = match snapshot.reference_said(reference) {
            Observed::Current { value } | Observed::AsOf { value, .. } => {
                value.about().map(|about| about.title.clone())
            }
            Observed::NotKnown | Observed::Unknown => None,
        };
        Read {
            name: snapshot.workspace(elm).map(|workspace| workspace.name.clone()),
            lines: snapshot.workspace_lines(elm).clone(),
            base,
            heard: snapshot.replies_heard(chat).iter().map(|heard| heard.ending).collect(),
            chip,
        }
    }

    fn said_by(n: u32) -> Read {
        Read {
            name: Some(format!("elm {n}")),
            lines: Observed::Current { value: LineCounts { added: n.into(), removed: 0 } },
            base: Some(format!("c{n}")),
            heard: vec![Ending::Stopped { through: ReplyPlace { block: 0, through: n } }],
            chip: Some(format!("Decide {n}")),
        }
    }
}

fn changed_file(path: &str, status: ChangeStatus) -> ChangedFile {
    ChangedFile { path: path.into(), from: None, status, lines: None, version: None, name_not_utf8: false }
}

fn changes_observation(workspace: &WorkspaceId, files: Vec<ChangedFile>) -> Observation {
    let changes = Observed::AsOf { value: ChangeSummary::new("c1".into(), files), as_of_ms: 1 };
    Observation::WorkspaceChanges { workspace_id: workspace.clone(), changes, rev: Rev::default() }
}

/// `None` where the hub sends none.
fn changed_paths(feed: &RecordsFeed, workspace: &WorkspaceId) -> Option<Vec<String>> {
    let snapshot = feed.snapshot();
    let Observed::AsOf { value, .. } = snapshot.workspace_changes(workspace)? else { return Some(Vec::new()) };
    Some(value.files.iter().map(|file| file.path.clone()).collect())
}

/// The same hub's revisions are lower after its database is replaced from a copy.
#[test]
fn a_hub_whose_revisions_are_lower_is_shown_as_soon_as_it_lists_each_level() {
    let (first_hub, elm, chat) = reconnect_hub(1, 50);
    let (second_hub, ..) = reconnect_hub(2, 0);
    let first_rev = first_hub.workspace_record(&elm).rev;
    let second_rev = second_hub.workspace_record(&elm).rev;
    assert!(
        first_rev > second_rev,
        "first hub ({first_rev:?}) must have higher revisions than second ({second_rev:?})"
    );

    let first = first_hub.connect("test").unwrap();
    let second = second_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&first);
    let feed = hub.records().unwrap();
    waiting::thread::until(TIMEOUT, "the first hub's records", || feed.connected());
    let _followed = feed.follow_workspace(&elm);
    let session = feed.snapshot().session(&chat).unwrap().clone();
    let _open = hub.open_session(&session, View::Own);
    let twelve = protocol::fixtures::issue("example/project", 12, "").asked().unwrap();
    let view = feed.chips().view();
    view.show(vec![client_core::ChipKey::Github(twelve.clone())]);
    let read = || Read::of(&feed, &elm, &chat, &twelve);
    waiting::thread::until(TIMEOUT, "what the first hub says at every level", || read() == Read::said_by(1));

    hub.carry_on_to(&second);

    waiting::thread::until(TIMEOUT, "what the second hub says at every level", || read() == Read::said_by(2));
}

#[test]
fn a_followed_workspace_s_changed_files_are_held_until_it_s_followed_no_more() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let (elm, oak) = (test_hub.workspace(&project, "elm"), test_hub.workspace(&project, "oak"));
    test_hub.observe(changes_observation(&elm, vec![changed_file("a.rs", ChangeStatus::Modified)]));
    let following = test_hub.following();
    let client = test_hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&client);
    let elm_followed = |level: &Level| *level == Level::Workspace { id: elm.clone() };

    let (pane, another) = (feed.follow_workspace(&elm), feed.follow_workspace(&elm));
    waiting::thread::until(TIMEOUT, "the initial files of elm", || {
        changed_paths(&feed, &elm) == Some(vec!["a.rs".to_string()])
    });
    test_hub.observe(changes_observation(&elm, vec![changed_file("b.rs", ChangeStatus::Added)]));

    let told = || changed_paths(&feed, &elm) == Some(vec!["b.rs".to_string()]);
    waiting::thread::until(TIMEOUT, "the feed's copy of elm's files", told);
    assert_eq!(changed_paths(&feed, &oak), None, "a workspace nothing follows");
    assert_eq!(following.count(elm_followed), 1, "followed once, however many handles are kept on it");
    drop(pane);
    // Followed after the first handle has gone, so once it is, what's followed is what's wanted without that one.
    let oak_followed = feed.follow_workspace(&oak);
    waiting::thread::until(TIMEOUT, "oak to be followed", || {
        following.any(|level| *level == Level::Workspace { id: oak.clone() })
    });
    assert_eq!(following.count(elm_followed), 1, "still followed through the other handle");
    assert!(told());
    drop((another, oak_followed));
    waiting::thread::until(TIMEOUT, "elm's files to be let go of", || changed_paths(&feed, &elm).is_none());
}

/// Followed on one hub, then on another that doesn't have it.
#[test]
fn a_workspace_the_hub_refuses_to_follow_holds_none_of_what_was_held_before() {
    let first_hub = TestHub::new();
    let project = first_hub.project("aspen");
    let elm = first_hub.workspace(&project, "elm");
    first_hub.observe(changes_observation(&elm, vec![changed_file("a.rs", ChangeStatus::Modified)]));
    let gone_hub = TestHub::new();
    let following = gone_hub.following();
    let client = first_hub.connect("test").unwrap();
    let without_it = gone_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let _followed = feed.follow_workspace(&elm);
    waiting::thread::until(TIMEOUT, "elm's files", || changed_paths(&feed, &elm).is_some());

    hub.carry_on_to(&without_it);

    waiting::thread::until(TIMEOUT, "the hub to be followed", || following.any(|level| *level == Level::Hub));
    waiting::thread::until(TIMEOUT, "elm's files to be let go of", || changed_paths(&feed, &elm).is_none());
}

/// The copy is on another connection, which no reply on the session's reaches.
#[test]
fn a_session_s_records_go_into_the_copy_its_view_is_handed() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat =
        test_hub.chat(&workspace, SessionStatus::Running, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let session = test_hub.session(&chat).unwrap();
    let elsewhere = test_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&elsewhere);
    let feed = hub.records().unwrap();

    let _open = hub.open_session(&session, View::Own);

    let held = || feed.snapshot().subagents(&chat).len();
    waiting::thread::until(TIMEOUT, "the chat's subagent to be held", || held() == 1);
}

/// A hub with one chat, whose subagent has finished with `report`. Each such hub gives its records the same IDs.
fn finished_subagent(report: &str) -> (TestHub, SessionId) {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let events = vec![subagent_started("toolu_1", "explore", "Look", "Look"), subagent_ended("toolu_1", report, 10)];
    let chat = test_hub.chat(&workspace, SessionStatus::Idle, events);
    (test_hub, chat)
}

/// The second hub tells it differently, so what's held after is what the new connection listed.
#[test]
fn an_open_sessions_subagents_are_listed_again_on_a_new_connection() {
    let (first_hub, chat) = finished_subagent("A README.");
    let (second_hub, _) = finished_subagent("A README and a licence.");
    let hub = Hub::caught_up_on(&first_hub.connect("test").unwrap());
    let feed = hub.records().unwrap();
    let _open = hub.open_session(&first_hub.session(&chat).unwrap(), View::Own);
    let report = || {
        let snapshot = feed.snapshot();
        let subagent = snapshot.subagent(&chat, &SubagentId::from("toolu_1"))?;
        (subagent.status == SubagentStatus::Finished).then(|| subagent.report.clone()).flatten()
    };
    waiting::thread::until(TIMEOUT, "the first hub's report", || report().as_deref() == Some("A README."));

    hub.carry_on_to(&second_hub.connect("test").unwrap());

    waiting::thread::until(TIMEOUT, "the second hub's report", || {
        report().as_deref() == Some("A README and a licence.")
    });
    let errors = feed.take_errors();
    assert!(errors.is_empty(), "{errors:?}");
}

/// The records stay while another follower, such as a subagent's tab beside its chat, still follows the session.
#[test]
fn a_client_that_stops_following_a_session_lets_go_of_its_records() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat =
        test_hub.chat(&workspace, SessionStatus::Running, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let session = test_hub.session(&chat).unwrap();
    let following = test_hub.following();
    let client = test_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let held = |feed: &RecordsFeed| feed.snapshot().subagents(&chat).len();
    let (chat_open, subagent_tab) = (hub.open_session(&session, View::Own), hub.open_session(&session, View::Own));
    waiting::thread::until(TIMEOUT, "the chat's subagent to be held", || held(&feed) == 1);
    // Each keeps the records once the hub has counted its follow, and takes them in before the session's one event.
    // So once each has the event, the tab still holds them after the chat lets go.
    let has_the_event = |open: &OpenSession| open.read(|log| matches!(log.row(0), Row::Event(_)));
    waiting::thread::until(TIMEOUT, "both to have taken in the session", || {
        has_the_event(&chat_open) && has_the_event(&subagent_tab)
    });

    let followed = |following: &Following| following.count(|level| *level == Level::Session { id: chat.clone() });

    drop(chat_open);
    // A follower lets go of its source before its subscription, so by the time the hub hears the chat stop following,
    // the chat has let go of the session's records.
    waiting::thread::until(TIMEOUT, "the chat to stop following", || followed(&following) == 1);
    let while_the_tab_follows = held(&feed);
    drop(subagent_tab);

    waiting::thread::until(TIMEOUT, "the subagent to be let go of", || held(&feed) == 0);
    assert_eq!(while_the_tab_follows, 1);
}

#[test]
fn the_app_gets_the_catalog_on_seven_even_when_six_refuses_it() {
    use client_core::OnHub;
    use protocol::capability::Claimed;
    use protocol::client::{ApiError, ClientRequest, ErrorCode};
    use protocol::model::{AgentDescription, AgentKind, AgentSignIn};

    let claude = protocol::fixtures::claude();
    let mut codex = AgentDescription {
        kind: AgentKind::Codex,
        name: "Codex".into(),
        usage_heading: "Codex usage".into(),
        sign_in: Some(AgentSignIn::ChatGpt),
        ..claude.clone()
    };
    codex.capabilities.asking.chat_questions = Some(Claimed {});
    let agents = vec![codex, claude];
    let hub = TestHub::builder().agents(agents.clone()).build();
    let project = hub.project("App");
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::AgentList),
        ApiError::new(ErrorCode::Unsupported, "no legacy catalog"),
    );

    let connect = hub.connector_with_seven();
    let window = OnHub::connect(move || connect(&"desktop".into()));
    waiting::thread::until(TIMEOUT, "the app to be ready", || window.hub().caught_up());

    let snapshot = window.hub().records().unwrap().snapshot();
    assert!(snapshot.project(&project).is_some());
    assert_eq!(hub.asked().count("agent_list"), 0);
    assert_eq!(snapshot.agents().described(), agents);
    assert_eq!(snapshot.agents().for_new_chat(), agents[0].kind);
}

#[test]
fn a_switch_listener_goes_stale_and_relists_capabilities_even_at_the_same_revision() {
    use std::sync::Arc;
    use std::time::Instant;

    use protocol::client::admin::HubConfigure;
    use protocol::client::switches::Switch;

    let service = TestHub::builder().build_info(test_hub::HubBuild::as_service()).build();
    let first = service.connector_with_seven()(&"desktop".into()).unwrap();
    let hub = Hub::caught_up_on(&first);
    let round = hub.round();
    let general = hub.watch_switches();
    let agents = hub.watch_switches();
    let before = general.wait_through(service.hub_settings().rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(before.auto_update, Some(true));
    assert!(Arc::ptr_eq(&before, &agents.current().unwrap().unwrap().value));
    let old = HubConfigure { settings: Switch::KeepAwake.change(false) };
    assert!(first.call(old).unwrap_err().is_unsupported());
    assert_eq!(service.asked().count("hub_configure"), 0);
    let unchanged = hub.set_switch(round, Switch::KeepAwake, true).unwrap();
    hub.commands().finished().recv_timeout(TIMEOUT).unwrap();
    while agents.changed().try_recv().is_ok() {}
    drop(service);
    waiting::thread::until(TIMEOUT, "the listener to become stale", || {
        agents.current().unwrap().is_some_and(|state| !state.fresh)
    });
    agents.changed().recv_timeout(TIMEOUT).unwrap();
    assert!(general.wait_through(before.through, Instant::now()).is_err());
    let records = hub.records().unwrap();
    assert_eq!(hub.switches(&general, &records.snapshot()), Some((None, *before)));

    let manual = TestHub::builder().runs_no_browser().build();
    assert_eq!(manual.hub_settings().rev, before.through);
    let refuse = manual.connector_allowing(|method| std::future::ready(method != "HubSwitches.current"));
    let denied = refuse(&"desktop".into()).unwrap();
    hub.carry_on_to(&denied);
    waiting::thread::until(TIMEOUT, "a refused switch read beside a working control feed", || {
        general.current().is_err() && records.snapshot().hub_settings().is_some()
    });
    assert!(hub.switches(&general, &records.snapshot()).is_none());

    let second = manual.connector_with_seven()(&"desktop".into()).unwrap();
    hub.carry_on_to(&second);
    let after = agents.wait_through(before.through, Instant::now() + TIMEOUT).unwrap();
    assert_eq!((after.browser_on, after.auto_update), (None, None));
    assert_eq!(unchanged.wait().unwrap(), Some((true, before.through)));
    assert!(hub.set_switch(round, Switch::KeepAwake, false).is_none());
    assert!(manual.hub_settings().keep_awake);
    let (_, saved) = hub.set_switch(hub.round(), Switch::KeepAwake, false).unwrap().wait().unwrap().unwrap();
    assert!(!general.wait_through(saved, Instant::now() + TIMEOUT).unwrap().keep_awake);
}

#[test]
fn refusing_selections_on_seven_never_uses_a_control_list_even_when_one_is_available() {
    use protocol::client::records::Projects;
    use protocol::client::{ClientRequest, ClientResponse};
    use protocol::fixtures::project;

    let hub = TestHub::builder().runs_no_browser().build();
    hub.wire().respond(
        |call| matches!(call, ClientRequest::RepoList),
        |_| Ok(ClientResponse::Repos(Projects { projects: vec![project("old")], repositories: vec![] })),
    );
    let connect = hub.connector_allowing(|method| std::future::ready(method != "Repositories.selections"));
    let denied = connect(&"cli".into()).unwrap();
    assert!(denied.repository_selections().is_err_and(|e| e.is_unauthorized()));
    assert_eq!(hub.asked().count("repo_list"), 0);
    let old = hub.connect("cli").unwrap().repository_selections().unwrap();
    assert_eq!(hub.asked().count("repo_list"), 1);
    assert!(old[0].repositories.is_empty());
    assert_eq!(old[0].origin.checkout(), Some("/old"));
}
