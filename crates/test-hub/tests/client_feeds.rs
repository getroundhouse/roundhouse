//! Multi-level [`RecordsFeed`] and [`Hub`] integration tests running against the real in-memory `hub::Hub` via
//! [`TestHub`].

use std::time::Duration;

use client_core::session_log::Row;
use client_core::{Hub, OpenSession, RecordsFeed, View};
use protocol::client::ObservationNotice;
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, Ending, Level, LineCounts, MessageId, Observation, Observed,
    ReferenceAsk, ReplyHeard, ReplyPlace, Rev, SessionId, SessionStatus, SettledBy, WorkspaceId,
};
use test_hub::events::subagent_started;
use test_hub::{Following, TestHub, World};

const TIMEOUT: Duration = Duration::from_secs(10);

/// Each level that has a list says `n`. Passing `extra_repos` advances SQLite's monotonic revision before the
/// workspace, session, replies, and observations are seeded, without changing `elm` or `chat`'s IDs.
fn reconnect_world(n: u32, extra_repos: usize) -> (World, WorkspaceId, SessionId) {
    let mut world = World::default();
    let repo = world.repo("aspen");
    let elm = world.workspace(&repo, "elm");
    let chat = world.chat(&elm, SessionStatus::Idle, Vec::new());
    for i in 0..extra_repos {
        world.repo(&format!("extra-{i}"));
    }
    world.workspace_mut(&elm).name = format!("elm {n}");
    let lines = Observed::Current { value: LineCounts { added: n.into(), removed: 0 } };
    let changes = Observed::Current { value: ChangeSummary::new(format!("c{n}").into(), Vec::new()) };
    world.observations = vec![
        Observation::WorkspaceLines { workspace_id: elm.clone(), lines, rev: Rev::default() },
        Observation::WorkspaceChanges { workspace_id: elm.clone(), changes, rev: Rev::default() },
    ];
    let heard = ReplyHeard {
        session_id: chat.clone(),
        message: MessageId::from("msg-1"),
        ending: Ending::Stopped { through: ReplyPlace { block: 0, through: n } },
        settled_by: SettledBy::Device,
        rev: Rev::default(),
    };
    world.replies_heard.insert(chat.clone(), vec![heard]);
    world.github_says.references.push(protocol::fixtures::issue("example/project", 12, &format!("Decide {n}")));
    (world, elm, chat)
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

fn changes_observation(workspace: &WorkspaceId, files: Vec<ChangedFile>, rev: Rev) -> Observation {
    let changes = Observed::AsOf { value: ChangeSummary::new("c1".into(), files), as_of_ms: 1 };
    Observation::WorkspaceChanges { workspace_id: workspace.clone(), changes, rev }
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
    let (first_world, elm, chat) = reconnect_world(1, 50);
    let (second_world, ..) = reconnect_world(2, 0);
    let first_hub = TestHub::start(first_world);
    let second_hub = TestHub::start(second_world);
    let first_rev = first_hub.store().get_workspace(&elm).unwrap().rev;
    let second_rev = second_hub.store().get_workspace(&elm).unwrap().rev;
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
    let view = feed.github().view();
    view.show(vec![twelve.clone()]);
    let read = || Read::of(&feed, &elm, &chat, &twelve);
    waiting::thread::until(TIMEOUT, "what the first hub says at every level", || read() == Read::said_by(1));

    hub.carry_on_to(&second);

    waiting::thread::until(TIMEOUT, "what the second hub says at every level", || read() == Read::said_by(2));
}

#[test]
fn a_followed_workspace_s_changed_files_are_held_until_it_s_followed_no_more() {
    let mut world = World::default();
    let repo = world.repo("aspen");
    let (elm, oak) = (world.workspace(&repo, "elm"), world.workspace(&repo, "oak"));
    world.observations =
        vec![changes_observation(&elm, vec![changed_file("a.rs", ChangeStatus::Modified)], Rev::new(2))];
    let next_rev = world.after();
    world.feed = vec![ObservationNotice::Copy(changes_observation(
        &elm,
        vec![changed_file("b.rs", ChangeStatus::Added)],
        next_rev,
    ))];
    let following = world.following.clone();
    let test_hub = TestHub::start(world);
    let client = test_hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&client);
    let elm_followed = |level: &Level| *level == Level::Workspace { id: elm.clone() };

    let (pane, another) = (feed.follow_workspace(&elm), feed.follow_workspace(&elm));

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
    let mut world = World::default();
    let repo = world.repo("aspen");
    let elm = world.workspace(&repo, "elm");
    world.observations =
        vec![changes_observation(&elm, vec![changed_file("a.rs", ChangeStatus::Modified)], Rev::new(2))];
    let gone = World::default();
    let following = gone.following.clone();
    let first_hub = TestHub::start(world);
    let gone_hub = TestHub::start(gone);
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
    let mut world = World::default();
    let repo = world.repo("aspen");
    let workspace = world.workspace(&repo, "elm");
    let chat =
        world.chat(&workspace, SessionStatus::Running, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let session = world.session(&chat).unwrap().clone();
    let test_hub = TestHub::start(world);
    let elsewhere = test_hub.connect("test").unwrap();
    let hub = Hub::caught_up_on(&elsewhere);
    let feed = hub.records().unwrap();

    let _open = hub.open_session(&session, View::Own);

    let held = || feed.snapshot().subagents(&chat).len();
    waiting::thread::until(TIMEOUT, "the chat's subagent to be held", || held() == 1);
}

/// The records stay while another follower, such as a subagent's tab beside its chat, still follows the session.
#[test]
fn a_client_that_stops_following_a_session_lets_go_of_its_records() {
    let mut world = World::default();
    let repo = world.repo("aspen");
    let workspace = world.workspace(&repo, "elm");
    let chat =
        world.chat(&workspace, SessionStatus::Running, vec![subagent_started("toolu_1", "explore", "Look", "Look")]);
    let session = world.session(&chat).unwrap().clone();
    let following = world.following.clone();
    let test_hub = TestHub::start(world);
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
