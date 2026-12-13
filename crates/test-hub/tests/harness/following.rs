//! What a client is told as it follows the real hub's records and a session's log, and what it's told once it stops.

use std::time::Duration;

use client_core::records::{HubRecords, Snapshot};
use client_core::{RecordsFeed, Subscription, SubscriptionItem};
use protocol::capability::settings::Settings;
use protocol::event::{EventBody, SessionEvent};
use protocol::model::{AgentKind, DiffSide, Level, Rev, Seq, SessionId, SessionStatus};
use test_hub::TestHub;

const TIMEOUT: Duration = Duration::from_secs(10);

fn turn_ended(hub: &TestHub, chat: &SessionId) -> bool {
    hub.session(chat).is_some_and(|session| session.status == SessionStatus::Idle && session.reply_seq.get() > 0)
}

/// The session's events, through the turn's end.
fn events_through_the_turn(followed: &Subscription) -> Vec<SessionEvent> {
    let mut events = Vec::new();
    while !events.iter().any(|event: &SessionEvent| matches!(event.body, EventBody::TurnEnded { .. })) {
        match followed.items.recv_timeout(TIMEOUT) {
            Ok(SubscriptionItem::Event(event)) => events.push(*event),
            Ok(_) => {}
            Err(error) => panic!("the session's events through its turn, with {events:?} so far: {error}"),
        }
    }
    events
}

#[test]
fn a_dropped_subscription_is_followed_no_more_and_its_connection_carries_on() {
    let hub = TestHub::scripted();
    let project = hub.project("aspen");
    let workspace = hub.workspace(&project, "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let following = hub.following();
    let client = hub.connect("test").unwrap();
    let followed = || following.count(|level| *level == Level::Session { id: chat.clone() });
    let first = client.follow_session(&chat, Seq::new(1)).unwrap();
    waiting::thread::until(TIMEOUT, "the hub to count the follow", || followed() == 1);

    drop(first);

    waiting::thread::until(TIMEOUT, "the hub to stop following the session", || followed() == 0);
    hub.queue_turn(|mut turn| async move {
        turn.say("hello");
    });
    client.session_prompt(&chat, "hello", None).unwrap();
    waiting::thread::until(TIMEOUT, "the turn to end", || turn_ended(&hub, &chat));
    let again = client.follow_session(&chat, Seq::new(1)).unwrap();
    let (followed, log) = (events_through_the_turn(&again), hub.events_from(&chat, Seq::default()));
    assert_eq!(followed, log[..followed.len()], "the log from its start");
}

/// The copy is on a separate connection from the calls that make the changes, so only what the hub tells it, and none
/// of the replies to those calls, can bring it the changes.
#[test]
fn a_client_copy_of_the_records_keeps_up_with_what_the_hub_lists() {
    let hub = TestHub::scripted();
    let project = hub.project("aspen");
    let workspace = hub.workspace(&project, "elm");
    let client = hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&hub.connect("the copy").unwrap());
    waiting::thread::until(TIMEOUT, "the copy to follow", || feed.connected());

    let session = client.session_create(&workspace, AgentKind::Claude, Settings::default(), None).unwrap();
    hub.queue_turn(|mut turn| async move {
        turn.say("hello");
    });
    client.session_prompt(&session.id, "hello", None).unwrap();
    waiting::thread::until(TIMEOUT, "the turn to end", || turn_ended(&hub, &session.id));
    let kept = client.comment_add(&workspace, "a.txt", DiffSide::New, 1, "Kept", None).unwrap();
    let removed = client.comment_add(&workspace, "a.txt", DiffSide::New, 2, "Removed", None).unwrap();
    client.comment_delete(&removed.id).unwrap();

    // A session's newest event and each record's revision move without a notice, so they're left out.
    let shown = |records: &Snapshot| {
        let mut workspaces = records.workspaces().to_vec();
        let mut sessions: Vec<_> = workspaces.iter().map(|w| records.sessions(&w.id).to_vec()).collect();
        for session in sessions.iter_mut().flatten() {
            (session.last_seq, session.updated_at_ms, session.rev) = (Seq::default(), 0, Rev::default());
        }
        for workspace in &mut workspaces {
            workspace.rev = Rev::default();
        }
        let comments: Vec<_> = workspaces.iter().map(|w| records.comments(&w.id).to_vec()).collect();
        (records.projects().to_vec(), workspaces, sessions, comments)
    };
    let listed = || {
        let mut listed = HubRecords::default();
        listed.apply_list(client.records().unwrap());
        shown(&listed.snapshot())
    };
    waiting::thread::until(TIMEOUT, "the copy to match a list", || shown(&feed.snapshot()) == listed());
    assert_eq!(feed.snapshot().comments(&workspace), [kept]);
}
