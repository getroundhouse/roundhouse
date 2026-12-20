//! Each end is told once, in the commit that ends it, and nothing is told of a follow that has ended.

use protocol::event::EventBody;
use protocol::model::{FollowEnd, QueuedPrompt, Seq, SetupStatus};
use protocol::prompt::{Prompt, PromptFrom};

use super::started::{
    archive, chat, how_it_ended, lisbon_id, made, pending, start, started, told, with_its_chat, with_its_prompt_queued,
};
use crate::store::tests::open_in;
use crate::store::{Ended, Judged, Move, Queued, Store, StoreError};

fn ends_with(store: &Store, judged: &Judged, said: &str, how: FollowEnd) {
    assert_eq!(told(store), [format!("{said}, which ended follow f.")]);
    assert_eq!(how_it_ended(store), Some(how));
    let changed: Vec<_> =
        judged.changed.iter().map(|follow| (follow.id.as_str(), follow.ended.map(|e| e.how))).collect();
    assert_eq!(changed, [("f", Some(how))], "what the commit that ended it returns, for the hub to tell");
    let chats: Vec<_> = judged.chats.iter().map(|chat| chat.id.as_str()).collect();
    assert_eq!(chats, ["s"]);
}

/// The agent of the started chat is sent the prompt, as the queue records it.
fn sent(store: &Store) -> Seq {
    let id = start().prompt_id();
    let from = PromptFrom::Session { session: "s".into() };
    let prompt = EventBody::UserPrompt { client_msg_id: Some(id.clone()), prompt: Prompt::new("Make it"), from };
    store.append(&chat(), None, &prompt, None, Some(&id), None).unwrap().event.seq
}

#[test]
fn its_agent_taking_the_prompt_ends_it_saying_how_its_setup_went() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    store.set_workspace_setup(&lisbon_id(), SetupStatus::Failed { code: Some(1) }).unwrap();
    let prompt = sent(&store);

    let taken = store.append(&chat(), None, &EventBody::PromptTaken { prompt }, None, None, None).unwrap();

    let said = "roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon has your prompt, though its setup failed \
                (exit 1), so its agent may find things missing";
    ends_with(&store, &taken.told, said, FollowEnd::PromptTaken);
}

#[test]
fn failing_to_queue_news_rolls_back_the_event_and_follow_until_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    let prompt = sent(&store);
    let event = EventBody::PromptTaken { prompt };
    let refuse_news = "CREATE TEMP TRIGGER refuse_news BEFORE UPDATE OF queued ON sessions
                       WHEN OLD.id = 's' BEGIN SELECT RAISE(ABORT, 'queue unavailable'); END";
    store.holding_writes().execute_batch(refuse_news).unwrap();

    let result = store.append(&chat(), None, &event, None, None, None);
    assert!(matches!(result, Err(StoreError::Database(_))));
    drop(store);

    let store = open_in(dir.path());
    assert!(store.read_events(&chat(), prompt.next(), 1, u64::MAX, false).unwrap().is_empty());
    assert_eq!(how_it_ended(&store), None);
    assert!(told(&store).is_empty());
    let taken = store.append(&chat(), None, &event, None, None, None).unwrap();
    assert_eq!(taken.event.seq, prompt.next());
    drop(store);

    let store = open_in(dir.path());
    let events = store.read_events(&chat(), prompt.next(), 2, u64::MAX, false).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].body, event);
    assert_eq!(how_it_ended(&store), Some(FollowEnd::PromptTaken));
    assert_eq!(told(&store).len(), 1);
}

#[test]
fn a_prompt_its_agent_couldnt_take_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    let prompt = sent(&store);

    let dropped = store.append(&chat(), None, &EventBody::PromptDropped { prompt }, None, None, None).unwrap();

    let said = "The agent of roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon couldn't take your prompt";
    ends_with(&store, &dropped.told, said, FollowEnd::PromptNotTaken);
}

#[test]
fn the_person_taking_the_prompt_out_of_the_queue_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);

    let removed = store.unqueue_prompt(&chat(), &start().prompt_id()).unwrap();

    let said = "The person took your prompt out of the queue of roundhouse://chat/s-lisbon in \
                roundhouse://workspace/w-lisbon";
    ends_with(&store, &removed.told, said, FollowEnd::PromptNotTaken);
}

#[test]
fn archiving_it_before_it_has_a_chat_ends_it_and_what_it_would_send() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    made(&store);

    let put_back = archive(&store, Ended::PutBack);
    assert_eq!((told(&store).len(), how_it_ended(&store)), (0, None), "an archive put back leaves it be");
    assert!(put_back.changed.is_empty());
    assert!(pending(&store).is_some());
    let archived = archive(&store, Ended::Done);

    let said = "The person archived roundhouse://workspace/w-lisbon before its chat had your prompt";
    ends_with(&store, &archived, said, FollowEnd::PromptNotTaken);
    assert_eq!(pending(&store), None, "so restoring it sends nothing");
}

#[test]
fn archiving_it_before_its_chat_has_the_prompt_names_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);

    let archived = archive(&store, Ended::Done);

    let said = "The person archived roundhouse://workspace/w-lisbon before roundhouse://chat/s-lisbon had your prompt";
    ends_with(&store, &archived, said, FollowEnd::PromptNotTaken);
}

/// What the started chat has queued, by ID.
fn queued_in_its_chat(store: &Store) -> Vec<String> {
    store.queue(&chat()).unwrap().into_iter().map(|queued| queued.client_msg_id.as_str().to_string()).collect()
}

/// The person queues another prompt behind the start's.
fn the_person_queues_one_too(store: &Store) {
    let (prompt, from) = (Prompt::new("And the tests"), PromptFrom::Person);
    let theirs = QueuedPrompt { intent: None, client_msg_id: "p-1".into(), prompt, from, compaction: None };
    let Queued::Done(_) = store.queue_prompt(&chat(), &theirs).unwrap() else { panic!("refused") };
}

/// So restoring it sends nothing once its agent has heard the prompt never arrived.
#[test]
fn archiving_it_once_the_prompt_is_queued_takes_the_prompt_out_of_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    the_person_queues_one_too(&store);

    let archived = archive(&store, Ended::Done);
    store.start_move(&lisbon_id(), Move::Restore).unwrap().expect("it was archived");
    store.end_move(&lisbon_id(), Move::Restore, Ended::Done).unwrap();
    archive(&store, Ended::Done);

    let said = "The person archived roundhouse://workspace/w-lisbon before roundhouse://chat/s-lisbon had your prompt";
    ends_with(&store, &archived, said, FollowEnd::PromptNotTaken);
    assert_eq!(queued_in_its_chat(&store), ["p-1"], "the person's prompt stays");
    let unqueued: Vec<_> = archived.unqueued.iter().map(|chat| (chat.id.as_str(), chat.queued.len())).collect();
    assert_eq!(unqueued, [("s-lisbon", 1)], "for clients to hear its queue changed");
}

/// So opening it again sends nothing once its agent has heard the prompt never arrived.
#[test]
fn closing_its_chat_once_the_prompt_is_queued_takes_the_prompt_out_of_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    the_person_queues_one_too(&store);

    let (_, closed) = store.set_session_closed(&chat(), Some(5)).unwrap();
    store.set_session_closed(&chat(), None).unwrap();
    store.set_session_closed(&chat(), Some(6)).unwrap();

    let said = "The person closed roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon before its agent had \
                your prompt";
    ends_with(&store, &closed, said, FollowEnd::PromptNotTaken);
    assert_eq!(queued_in_its_chat(&store), ["p-1"], "the person's prompt stays");
}

#[test]
fn closing_its_chat_before_its_agent_has_the_prompt_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);

    let (_, closed) = store.set_session_closed(&chat(), Some(5)).unwrap();

    let said = "The person closed roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon before its agent had \
                your prompt";
    ends_with(&store, &closed, said, FollowEnd::PromptNotTaken);
}

#[test]
fn deleting_its_chat_before_the_prompt_is_queued_ends_it_and_what_it_would_send() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let (_, _, deleted) = store.delete_unused_session(&chat()).unwrap().expect("nothing was sent in it");

    let said = "The person closed roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon before its agent had \
                your prompt";
    ends_with(&store, &deleted, said, FollowEnd::PromptNotTaken);
    assert_eq!(pending(&store), None);
}

#[test]
fn closing_another_chat_in_it_leaves_it_be() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_prompt_queued(&store);
    let mut another = crate::store::tests::idle_session(1);
    (another.session.id, another.session.workspace_id) = ("s-other".into(), lisbon_id());
    store.insert_session(&another, None).unwrap();

    let (_, closed) = store.set_session_closed(&"s-other".into(), Some(5)).unwrap();

    assert!(closed.changed.is_empty());
    assert_eq!((told(&store).len(), how_it_ended(&store)), (0, None));
}

#[test]
fn making_it_failing_ends_it_with_why() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());

    let (_, discarded) = store.discard_workspace(&lisbon_id(), "couldn't find origin/nope").unwrap();

    ends_with(
        &store,
        &discarded,
        "Roundhouse couldn't make roundhouse://workspace/w-lisbon: couldn't find origin/nope",
        FollowEnd::NotMade,
    );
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
fn its_chat_not_starting_ends_it_and_what_it_would_send() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    made(&store);

    let not_started = store.chat_not_started(&lisbon_id(), "the store couldn't be written").unwrap();

    let said = "Roundhouse made roundhouse://workspace/w-lisbon but couldn't start its chat (the store couldn't be \
                written)";
    ends_with(&store, &not_started, said, FollowEnd::PromptNotTaken);
    assert_eq!(pending(&store), None);
}

/// The chat stays, with nothing queued.
#[test]
fn its_chat_refusing_what_the_agent_asked_for_ends_it_and_what_it_would_send() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let refused = store.start_settings_refused(&lisbon_id(), &chat(), "claude has no plan mode.").unwrap();

    let said = "Roundhouse started roundhouse://chat/s-lisbon in roundhouse://workspace/w-lisbon but couldn't give it \
                what you asked for (claude has no plan mode), so it didn't send your prompt";
    ends_with(&store, &refused, said, FollowEnd::PromptNotTaken);
    assert_eq!(pending(&store), None);
    assert!(store.get_session(&chat()).unwrap().session.queued.is_empty());
}

/// Each end the store can tell, from where it can, after the person's Stop, which is all the agent hears.
#[test]
fn after_the_persons_stop_nothing_more_is_told() {
    /// Each end's name, where it starts from, and what ends it.
    type End = (&'static str, fn(&Store), fn(&Store) -> Judged);
    let queued: fn(&Store) = with_its_prompt_queued;
    let ends: [End; 10] = [
        ("taken", queued, |store| {
            let prompt = sent(store);
            store.append(&chat(), None, &EventBody::PromptTaken { prompt }, None, None, None).unwrap().told
        }),
        ("dropped", queued, |store| {
            let prompt = sent(store);
            store.append(&chat(), None, &EventBody::PromptDropped { prompt }, None, None, None).unwrap().told
        }),
        ("removed", queued, |store| store.unqueue_prompt(&chat(), &start().prompt_id()).unwrap().told),
        ("archived", queued, |store| archive(store, Ended::Done)),
        ("closed", queued, |store| store.set_session_closed(&chat(), Some(5)).unwrap().1),
        ("not made", |_| {}, |store| store.discard_workspace(&lisbon_id(), "couldn't fetch").unwrap().1),
        (
            "cut off",
            |_| {},
            |store| {
                store.take_unfinished_workspaces().unwrap();
                Judged::default()
            },
        ),
        ("chat not started", made, |store| store.chat_not_started(&lisbon_id(), "the disk is full").unwrap()),
        ("settings refused", with_its_chat, |store| {
            store.start_settings_refused(&lisbon_id(), &chat(), "claude has no plan mode.").unwrap()
        }),
        ("stopped again", queued, |store| {
            assert_eq!(store.call_off_session_follow(&"s".into(), &"f".into(), 6).unwrap(), None);
            Judged::default()
        }),
    ];
    for (end, before, ending) in ends {
        let dir = tempfile::tempdir().unwrap();
        let store = started(dir.path());
        before(&store);
        let stopped = store.call_off_session_follow(&"s".into(), &"f".into(), 5).unwrap();
        assert!(stopped.is_some(), "{end}");

        let judged = ending(&store);

        assert!(judged.changed.is_empty() && judged.chats.is_empty(), "{end}");
        let said = "The person stopped following the start of roundhouse://workspace/w-lisbon, which ended \
                    follow f.";
        assert_eq!(told(&store), [said], "{end}");
        assert_eq!(how_it_ended(&store), Some(FollowEnd::CalledOffByPerson), "{end}");
    }
}
