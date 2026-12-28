//! Each end is told once, in the commit that ends it, and nothing is told of a follow that has ended.

use protocol::model::FollowEnd;
use protocol::worker::sessions::{PromptFailure, WorkerEvent};

use super::started::{
    archive, chat, fails, how_it_ended, lisbon_id, made, pending, start, started, takes, told, unfollow, with_its_chat,
    with_its_prompt_on_its_way, with_its_prompt_sent,
};
use crate::lifecycle::{Evidence, Input};
use crate::store::follows::scripted::plays;
use crate::store::tests::open_in;
use crate::store::{FromWorker, Judged, Schedule, Store, lock};

fn rejected() -> PromptFailure {
    PromptFailure::Rejected("too long".into())
}

fn close(store: &Store) -> Judged {
    store.closes("s-lisbon", true).told
}

fn stop(store: &Store) -> Judged {
    store.stops("s-lisbon").told
}

/// What ends it, from where, what its agent hears and how it ended.
type End = (&'static str, Step, fn(&Store) -> Judged, &'static str, FollowEnd);

type Step = fn(&Store);

const NOT_TAKEN: &str =
    "The agent of roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon couldn't take your prompt";
const UNCONFIRMED: &str = "Roundhouse couldn't confirm whether the agent of roundhouse://chat/s-lisbon in \
                           roundhouse://workspace/w-lisbon has your prompt";
const CLOSED: &str = "The person closed roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon before its agent \
                      had your prompt";

#[expect(clippy::too_many_lines, reason = "a flat table of every way a start ends")]
fn ends() -> [End; 15] {
    use FollowEnd::{NotMade, PromptNotTaken, PromptTaken};
    let (sent, on_its_way): (Step, Step) = (with_its_prompt_sent, with_its_prompt_on_its_way);
    let has_it = "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon has your prompt";
    [
        ("taken", sent, takes, has_it, PromptTaken),
        (
            "taken after its setup failed",
            |store| {
                with_its_prompt_sent(store);
                store.sets_up(&lisbon_id(), 1);
            },
            takes,
            "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon has your prompt, though its setup failed \
             (exit 1), so its agent may find things missing",
            PromptTaken,
        ),
        ("refused", sent, |store| fails(store, rejected()), NOT_TAKEN, PromptNotTaken),
        (
            "unconfirmed",
            sent,
            |store| fails(store, PromptFailure::Unconfirmed("the agent exited".into())),
            UNCONFIRMED,
            PromptNotTaken,
        ),
        ("stopped", sent, stop, NOT_TAKEN, PromptNotTaken),
        (
            "taken after its chat was stopped",
            |store| {
                with_its_prompt_on_its_way(store);
                assert!(stop(store).changed.is_empty(), "its agent may have it");
            },
            takes,
            has_it,
            PromptTaken,
        ),
        (
            "its worker lost on the way",
            on_its_way,
            |store| plays("s-lisbon", |schedule| store.worker_lost(schedule)).told,
            UNCONFIRMED,
            PromptNotTaken,
        ),
        (
            "archived before it had a chat",
            made,
            archive,
            "The person archived roundhouse://workspace/w-lisbon before its chat had your prompt",
            PromptNotTaken,
        ),
        (
            "archived",
            sent,
            archive,
            "The person archived roundhouse://workspace/w-lisbon before roundhouse://chat/s-lisbon had your prompt",
            PromptNotTaken,
        ),
        ("closed", sent, close, CLOSED, PromptNotTaken),
        ("closed before its prompt was sent", with_its_chat, close, CLOSED, PromptNotTaken),
        (
            "deleted",
            with_its_chat,
            |store| store.delete_unused_session(&chat()).unwrap().expect("nothing was sent in it").2,
            CLOSED,
            PromptNotTaken,
        ),
        (
            "not made",
            |_| {},
            |store| store.discard_workspace(&lisbon_id(), "couldn't find origin/nope").unwrap().1,
            "Roundhouse couldn't make roundhouse://workspace/w-lisbon: couldn't find origin/nope",
            NotMade,
        ),
        (
            "not started",
            made,
            |store| store.chat_not_started(&lisbon_id(), "the store couldn't be written").unwrap(),
            "Roundhouse made roundhouse://workspace/w-lisbon but couldn't start its chat (the store couldn't be \
             written)",
            PromptNotTaken,
        ),
        (
            "settings refused",
            with_its_chat,
            |store| store.start_settings_refused(&lisbon_id(), &chat(), "claude has no plan mode.").unwrap(),
            "Roundhouse started roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon but couldn't give it \
             what you asked for (claude has no plan mode), so it didn't send your prompt",
            PromptNotTaken,
        ),
    ]
}

/// Whatever ends it first, nothing is left to send.
#[test]
fn each_end_is_told_once_as_it_ends() {
    for (end, before, ending, said, how) in ends() {
        let dir = tempfile::tempdir().unwrap();
        let store = started(dir.path());
        before(&store);

        let judged = ending(&store);

        assert_eq!(told(&store), [format!("{said}, which ended follow f.")], "{end}");
        assert_eq!(how_it_ended(&store), Some(how), "{end}");
        let changed: Vec<_> =
            judged.changed.iter().map(|follow| (follow.id.as_str(), follow.ended.map(|ended| ended.how))).collect();
        assert_eq!(changed, [("f", Some(how))], "{end}: for the hub to tell once it's committed");
        assert_eq!(judged.chats, ["s".into()].into(), "{end}");
        assert_eq!(pending(&store), None, "{end}");
    }
}

#[test]
fn nothing_more_is_told_once_the_person_stops_following_it() {
    for (end, before, ending, ..) in ends() {
        let dir = tempfile::tempdir().unwrap();
        let store = started(dir.path());
        before(&store);
        unfollow(&store);

        let judged = ending(&store);

        assert!(judged.changed.is_empty() && judged.chats.is_empty(), "{end}");
        let stopped =
            "The person stopped following the start of roundhouse://workspace/w-lisbon, which ended follow f.";
        assert_eq!(told(&store), [stopped], "{end}");
        assert_eq!(how_it_ended(&store), Some(FollowEnd::CalledOffByPerson), "{end}");
        assert_eq!(pending(&store), None, "{end}");
    }
}

#[test]
fn a_restart_while_making_it_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());

    let unfinished = store.take_unfinished_workspaces().unwrap();

    assert_eq!(unfinished.len(), 1);
    assert_eq!(
        told(&store),
        ["Roundhouse restarted while making roundhouse://workspace/w-lisbon, so it's gone, which ended follow f."]
    );
    assert_eq!(how_it_ended(&store), Some(FollowEnd::NotMade));
}

#[test]
fn failing_to_send_the_news_keeps_nothing_of_the_end_until_its_worker_says_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_on_its_way(&store);
    let taken =
        WorkerEvent::PromptAccepted { prompt: start().prompt_id(), run: protocol::model::RunId::new(1), turn: None };
    let taken = store.worker_event("s-lisbon", taken);
    let record = |store: &Store| store.record_worker_event(&mut Schedule::new(chat()), &taken, FromWorker::default());
    lock(&store.writer)
        .execute_batch(
            "CREATE TEMP TRIGGER refuse_news BEFORE INSERT ON scheduled_prompts
             WHEN NEW.session_id = 's' BEGIN SELECT RAISE(ABORT, 'no room'); END",
        )
        .unwrap();
    let before = store.saved_session(&chat()).unwrap();
    assert!(record(&store).is_err());
    drop(store);

    let store = open_in(dir.path());
    assert_eq!(store.saved_session(&chat()).unwrap(), before);
    assert_eq!((how_it_ended(&store), told(&store).len()), (None, 0));
    assert_eq!(record(&store).unwrap(), crate::store::Report::Recorded);
    assert_eq!((how_it_ended(&store), told(&store).len()), (Some(FollowEnd::PromptTaken), 1));
}

#[test]
fn an_archive_called_off_and_closing_another_chat_leave_it_be() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);
    let mut another = crate::store::tests::idle_session(1);
    (another.session.id, another.session.workspace_id) = ("s-other".into(), lisbon_id());
    store.insert_session(&another, None).unwrap();

    store.advance_workspace(&lisbon_id(), Input::Archive, None).unwrap().expect("it was ready");
    let called_off = store.advances(&lisbon_id(), Evidence::Blocked);
    let closed = store.closes("s-other", true).told;

    assert!(called_off.changed.is_empty() && closed.changed.is_empty());
    assert_eq!((told(&store).len(), how_it_ended(&store)), (0, None));
    assert!(pending(&store).is_some());
}

/// Its agent has heard that the prompt never arrived.
#[test]
fn restoring_it_or_opening_its_chat_again_sends_nothing() {
    let undone: [(Step, Step); 2] = [
        (
            |store| drop(archive(store)),
            |store| {
                store.advance_workspace(&lisbon_id(), Input::Restore, None).unwrap().expect("it was archived");
                store.advances(&lisbon_id(), Evidence::Restored);
            },
        ),
        (|store| drop(close(store)), |store| drop(store.closes("s-lisbon", false))),
    ];
    for (ends, undo) in undone {
        for before in [with_its_chat, with_its_prompt_sent] as [Step; 2] {
            let dir = tempfile::tempdir().unwrap();
            let store = started(dir.path());
            before(&store);
            ends(&store);
            undo(&store);

            assert!(store.saved_session(&chat()).unwrap().queue.is_empty());
            assert!(!store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap().0);
            assert_eq!(told(&store).len(), 1);
        }
    }
}
