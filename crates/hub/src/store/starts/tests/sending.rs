//! What the hub keeps as it carries a start on: its chat, then its prompt queued, each written only while the start is
//! there.

use protocol::model::Seq;
use protocol::prompt::PromptFrom;

use super::started::{chat, lisbon, lisbon_id, made, pending, start, started, with_a_chat, with_its_chat};
use crate::store::{Ended, Move};

#[test]
fn its_chat_is_kept_as_the_starts_and_as_started_by_whoever_started_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_a_chat(&store);

    let kept = store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap().expect("its start is there");

    assert_eq!(kept.session.started_by, lisbon().started_by);
    assert_eq!(store.get_session(&chat()).unwrap().session.started_by, lisbon().started_by);
    assert_eq!(pending(&store).and_then(|start| start.session), Some(chat()));
}

/// From the chat that asked for it, under the ID that finds its follow, in the commit that clears what the start would
/// send, so a restart either sends it from the queue or carries the start on.
#[test]
fn its_prompt_is_queued_from_the_asking_chat_as_what_the_start_would_send_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let queued = store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap().expect("its start is there");

    let [prompt] = queued.session.queued.as_slice() else { panic!("{:?}", queued.session.queued) };
    assert_eq!(prompt.client_msg_id, start().prompt_id());
    assert_eq!(prompt.prompt.text, "Make the build faster");
    assert_eq!(prompt.from, PromptFrom::Session { session: "s".into() });
    assert_eq!(pending(&store), None);
    assert_eq!(store.get_session(&chat()).unwrap().session.queued, queued.session.queued);
}

/// As when the person archived the workspace meanwhile, which cleared it.
#[test]
fn nothing_is_kept_for_a_start_that_has_gone_or_isnt_the_follows() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let another = store.queue_start_prompt(&lisbon_id(), &"f-other".into()).unwrap();
    store.start_move(&lisbon_id(), Move::Archive).unwrap().expect("it was ready");
    store.end_move(&lisbon_id(), Move::Archive, Ended::Done).unwrap();
    let chat_kept = store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap();
    let queued = store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap();

    assert!(another.is_none() && chat_kept.is_none() && queued.is_none());
    assert!(store.get_session(&chat()).unwrap().session.queued.is_empty());
    assert_eq!(store.get_session(&chat()).unwrap().session.started_by, lisbon().started_by, "as it was kept");
    assert!(store.read_events(&chat(), Seq::FIRST, 10, u64::MAX, false).unwrap().is_empty());
}

/// Only a ready one, which the next hub carries on once it serves. One being made is the next hub's to remove.
#[test]
fn a_start_is_carried_on_by_the_next_hub_once_its_workspace_is_ready_and_until_its_prompt_is_queued() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());

    let making = store.ready_starts().unwrap();
    made(&store);
    let ready = store.ready_starts().unwrap();
    with_its_chat(&store);
    store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap();
    let queued = store.ready_starts().unwrap();

    assert_eq!((making, ready, queued), (vec![], vec![lisbon_id()], vec![]));
}
