//! Multi-level [`RecordsFeed`] and [`Hub`] integration tests running against the real in-memory `hub::Hub` via
//! [`TestHub`].

use client_core::{Hub, RecordsFeed, TranscriptReader, View};
use protocol::client::account_limits::AccountLimitsClient;
use protocol::client::switches::HubSwitchesClient;
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChatId, Ending, Level, LineCounts, MessageId, Observation, Observed,
    ReferenceAsk, ReplyPlace, Rev, SettledBy, SubagentId, SubagentStatus, WorkspaceId,
};
use test_hub::events::{subagent_ended, subagent_started};
use test_hub::{Following, TestHub, Turn};

/// Each level that has a list says `n`. Passing `extra_repos` advances SQLite's monotonic revision before the
/// workspace, chat, replies, and observations are seeded, without changing `elm` or `chat`'s IDs.
fn reconnect_hub(n: u32, extra_repos: usize) -> (TestHub, WorkspaceId, ChatId) {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let elm = hub.workspace(&project, "elm");
    let chat = hub.chat(&elm, Turn::Idle, Vec::new());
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
    fn of(feed: &RecordsFeed, elm: &WorkspaceId, chat: &ChatId, reference: &ReferenceAsk) -> Read {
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

    let first = first_hub.connector_with_seven()(&"test".into()).unwrap();
    let second = second_hub.connector_with_seven()(&"test".into()).unwrap();
    let hub = Hub::caught_up_on(&first);
    let feed = hub.records().unwrap();
    waiting::thread::wait("the first hub's records", || feed.connected());
    let _followed = feed.follow_workspace(&elm);
    let _open = hub.open_transcript(&chat, View::Own);
    let twelve = protocol::fixtures::issue("example/project", 12, "").asked().unwrap();
    let view = feed.chips().view();
    view.show(vec![client_core::ChipKey::Github(twelve.clone())]);
    let read = || Read::of(&feed, &elm, &chat, &twelve);
    waiting::thread::wait("what the first hub says at every level", || read() == Read::said_by(1));

    hub.carry_on_to(&second);

    waiting::thread::wait("what the second hub says at every level", || read() == Read::said_by(2));
}

#[test]
fn a_followed_workspace_s_changed_files_are_held_until_it_s_followed_no_more() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let (elm, oak) = (test_hub.workspace(&project, "elm"), test_hub.workspace(&project, "oak"));
    test_hub.observe(changes_observation(&elm, vec![changed_file("a.rs", ChangeStatus::Modified)]));
    let following = test_hub.following();
    let client = test_hub.connector_with_seven()(&"test".into()).unwrap();
    let feed = RecordsFeed::start(&client);
    let elm_followed = |level: &Level| *level == Level::Workspace { id: elm.clone() };

    let (pane, another) = (feed.follow_workspace(&elm), feed.follow_workspace(&elm));
    waiting::thread::wait("the initial files of elm", || changed_paths(&feed, &elm) == Some(vec!["a.rs".to_string()]));
    test_hub.observe(changes_observation(&elm, vec![changed_file("b.rs", ChangeStatus::Added)]));

    let told = || changed_paths(&feed, &elm) == Some(vec!["b.rs".to_string()]);
    waiting::thread::wait("the feed's copy of elm's files", told);
    assert_eq!(changed_paths(&feed, &oak), None, "a workspace nothing follows");
    assert_eq!(following.count(elm_followed), 1, "followed once, however many handles are kept on it");
    drop(pane);
    // Followed after the first handle has gone, so once it is, what's followed is what's wanted without that one.
    let oak_followed = feed.follow_workspace(&oak);
    waiting::thread::wait("oak to be followed", || {
        following.any(|level| *level == Level::Workspace { id: oak.clone() })
    });
    assert_eq!(following.count(elm_followed), 1, "still followed through the other handle");
    assert!(told());
    drop((another, oak_followed));
    waiting::thread::wait("both details to be released", || {
        let snapshot = feed.snapshot();
        following.count(elm_followed) == 0
            && snapshot.workspace_detail(&elm).is_none()
            && snapshot.workspace_detail(&oak).is_none()
    });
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
    let client = first_hub.connector_with_seven()(&"test".into()).unwrap();
    let without_it = gone_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let _followed = feed.follow_workspace(&elm);
    waiting::thread::wait("elm's files", || changed_paths(&feed, &elm).is_some());

    hub.carry_on_to(&without_it);

    waiting::thread::wait("the hub to be followed", || following.any(|level| *level == Level::Hub));
    waiting::thread::wait("the new hub to confirm elm is missing", || {
        let snapshot = feed.snapshot();
        snapshot.workspaces_loaded() && snapshot.workspaces().is_empty() && snapshot.workspace_missing(&elm)
    });
    assert_eq!(changed_paths(&feed, &elm), None);
}

/// The copy is on another connection, which no reply on the chat's reaches.
#[test]
fn a_chats_records_go_into_the_copy_its_view_is_handed() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat = test_hub.chat(&workspace, Turn::Working, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let elsewhere = test_hub.connector_with_seven()(&"test".into()).unwrap();
    let hub = Hub::caught_up_on(&elsewhere);
    let feed = hub.records().unwrap();

    let _open = hub.open_transcript(&chat, View::Own);

    let held = || feed.snapshot().subagents(&chat).len();
    waiting::thread::wait("the chat's subagent to be held", || held() == 1);
}

/// A hub with one chat, whose subagent has finished with `report`. Each such hub gives its records the same IDs.
fn finished_subagent(report: &str) -> (TestHub, ChatId) {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let events = vec![subagent_started("toolu_1", "explore", "Look", "Look"), subagent_ended("toolu_1", report, 10)];
    let chat = test_hub.chat(&workspace, Turn::Idle, events);
    (test_hub, chat)
}

/// The second hub tells it differently, so what's held after is what the new connection listed.
#[test]
fn an_open_chats_subagents_are_listed_again_on_a_new_connection() {
    let (first_hub, chat) = finished_subagent("A README.");
    let (second_hub, _) = finished_subagent("A README and a licence.");
    let hub = Hub::caught_up_on(&first_hub.connector_with_seven()(&"test".into()).unwrap());
    let feed = hub.records().unwrap();
    let _open = hub.open_transcript(&chat, View::Own);
    let report = || {
        let snapshot = feed.snapshot();
        let subagent = snapshot.subagent(&chat, &SubagentId::from("toolu_1"))?;
        (subagent.status == SubagentStatus::Finished).then(|| subagent.report.clone()).flatten()
    };
    waiting::thread::wait("the first hub's report", || report().as_deref() == Some("A README."));

    hub.carry_on_to(&second_hub.connector_with_seven()(&"test".into()).unwrap());

    waiting::thread::wait("the second hub's report", || report().as_deref() == Some("A README and a licence."));
    let errors = feed.take_errors();
    assert!(errors.is_empty(), "{errors:?}");
}

/// The records stay while another follower, such as a subagent's tab beside its chat, still follows the chat.
#[test]
fn a_client_that_stops_following_a_chat_lets_go_of_its_records() {
    let test_hub = TestHub::new();
    let project = test_hub.project("aspen");
    let workspace = test_hub.workspace(&project, "elm");
    let chat = test_hub.chat(&workspace, Turn::Working, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let following = test_hub.following();
    let client = test_hub.connector_with_seven()(&"test".into()).unwrap();
    let hub = Hub::caught_up_on(&client);
    let feed = hub.records().unwrap();
    let held = |feed: &RecordsFeed| feed.snapshot().subagents(&chat).len();
    let (chat_open, subagent_tab) = (hub.open_transcript(&chat, View::Own), hub.open_transcript(&chat, View::Own));
    waiting::thread::wait("the chat's subagent to be held", || held(&feed) == 1);
    let followed = |following: &Following| following.count(|level| *level == Level::Chat { id: chat.clone() });
    let has_the_event = |open: &TranscriptReader| open.read(client_core::transcript_log::TranscriptLog::complete);
    waiting::thread::wait("both to have taken in the chat", || {
        followed(&following) == 1 && has_the_event(&chat_open) && has_the_event(&subagent_tab)
    });

    drop(chat_open);
    assert_eq!(followed(&following), 1);
    let while_the_tab_follows = held(&feed);
    drop(subagent_tab);

    waiting::thread::wait("the subagent to be let go of", || held(&feed) == 0 && followed(&following) == 0);
    assert_eq!(while_the_tab_follows, 1);
}

#[test]
fn the_app_gets_the_catalog_on_seven_even_when_six_refuses_it() {
    use client_core::OnHub;
    use protocol::capability::Claimed;
    use protocol::client::{ApiError, ClientRequest, ErrorCode};
    use protocol::model::{AgentDescription, AgentKind, AgentSignIn, ModelService};
    use test_hub::AgentOffer;

    let claude = protocol::fixtures::claude();
    let mut codex = AgentDescription {
        kind: AgentKind::Codex,
        name: "Codex".into(),
        usage_heading: "Codex usage".into(),
        sign_in: Some(AgentSignIn::ChatGpt),
        ..claude.clone()
    };
    codex.capabilities.asking.chat_questions = Some(Claimed {});
    let offers = vec![
        AgentOffer::discoverable(codex.clone(), Some(ModelService::OpenAi)),
        AgentOffer::static_models(claude.clone(), protocol::fixtures::claude_models()),
    ];
    let agents = vec![codex, claude];
    let hub = TestHub::builder().agent_offers(offers).build();
    let project = hub.project("App");
    hub.wire().refuse(
        |request| matches!(request, ClientRequest::AgentList),
        ApiError::new(ErrorCode::Unsupported, "no legacy catalog"),
    );

    let connect = hub.connector_with_seven();
    let window = OnHub::connect(move || connect(&"desktop".into()));
    waiting::thread::wait("the app to be ready", || window.hub().caught_up());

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

    use protocol::client::switches::{SetOutcome, Switch};

    let service = TestHub::builder().build_info(test_hub::HubBuild::as_service()).build();
    let first = service.connector_with_seven()(&"desktop".into()).unwrap();
    let hub = Hub::caught_up_on(&first);
    let switches: HubSwitchesClient = hub.client();
    let general = client_core::ListWatch::new(switches.current());
    let agents = client_core::ListWatch::new(hub.client::<HubSwitchesClient>().current());
    let before = general.wait_through(service.hub_settings().rev, Instant::now() + waiting::LIMIT).unwrap();
    assert_eq!(before.auto_update, Some(true));
    assert!(Arc::ptr_eq(&before, &agents.current().unwrap().unwrap().value));
    let keep_awake = |on| switches.set(Switch::KeepAwake, on).enqueue()?.wait();
    assert_eq!(keep_awake(true), Ok(SetOutcome::Applied));
    while agents.changed().try_recv().is_ok() {}
    drop(service);
    waiting::thread::wait("the listener to become stale", || {
        agents.current().unwrap().is_some_and(|state| !state.fresh)
    });
    agents.changed().recv_timeout(waiting::LIMIT).unwrap();
    assert!(general.wait_through(before.through, Instant::now()).is_err());
    let records = hub.records().unwrap();
    let stale = general.current().unwrap().unwrap();
    assert_eq!(stale.value, before);
    assert!(!stale.fresh);
    assert_eq!(keep_awake(false), Err(rrpc::Error::Disconnected));

    let manual = TestHub::builder().runs_no_browser().build();
    assert_eq!(manual.hub_settings().rev, before.through);
    let omitted = manual.wire().omit_seven("HubSwitches.current");
    let without = manual.connector_with_seven()(&"desktop".into()).unwrap();
    hub.carry_on_to(&without);
    waiting::thread::wait("a hub without the switch read beside a working control feed", || {
        general.current().is_err() && records.snapshot().hub_settings().is_some()
    });
    assert!(general.current().is_err());

    omitted.store(false, std::sync::atomic::Ordering::Relaxed);
    let second = manual.connector_with_seven()(&"desktop".into()).unwrap();
    hub.carry_on_to(&second);
    let after = agents.wait_through(before.through, Instant::now() + waiting::LIMIT).unwrap();
    assert_eq!((after.browser_on, after.auto_update), (None, None));
    assert!(manual.hub_settings().keep_awake);
    assert_eq!(
        hub.client::<HubSwitchesClient>().set(Switch::KeepAwake, false).enqueue().unwrap().wait(),
        Ok(SetOutcome::Applied)
    );
    waiting::thread::wait("the listener to show Keep awake off", || {
        general.fresh().unwrap().is_some_and(|s| !s.keep_awake)
    });
}

#[test]
fn a_clients_limits_follow_what_the_hub_hears() {
    use protocol::fixtures::limits::share;
    use protocol::model::AccountId;
    use protocol::model::limits::{A_WEEK, Limit};

    let (work, resets_at_ms) = (AccountId::from("work"), 9_000);
    let service = TestHub::new();
    service.accounts().add(&protocol::fixtures::account(work.as_str()));
    let hub = Hub::caught_up_on(&service.connector_with_seven()(&"desktop".into()).unwrap());
    let limits = client_core::ListWatch::new(hub.client::<AccountLimitsClient>().heard());
    let left = || limits.heard().of(&work).week(resets_at_ms - 1).and_then(Limit::left_percent);
    let week = |used_percent| share(A_WEEK, used_percent, resets_at_ms);

    service.hear_limits(work.clone(), vec![week(40)]);
    waiting::thread::wait("the week as it was first heard", || left() == Some(60));
    service.hear_limits(work.clone(), vec![week(75)]);
    waiting::thread::wait("the week as it was heard again", || left() == Some(25));
}
