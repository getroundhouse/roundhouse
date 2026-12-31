//! What the hub keeps as it carries a start on: its chat, then its prompt, each written only while the start is there.

use protocol::client::related_records::{Start, Target};
use protocol::model::Seq;
use protocol::prompt::PromptFrom;

use super::started::{archive, chat, lisbon, lisbon_id, made, pending, start, started, with_a_chat, with_its_chat};
use crate::scheduling::Disposition;
use crate::store::View;

#[test]
fn its_chat_is_kept_as_the_starts_and_as_started_by_whoever_started_the_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_a_chat(&store);
    let caller = protocol::model::ChatId::from("s");
    let starts = store.watch(View::Related(caller.clone()));

    let kept = store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap().expect("its start is there");

    assert_eq!(kept.started_by, lisbon().started_by);
    assert_eq!(store.chat(&chat()).unwrap().started_by, lisbon().started_by);
    assert_eq!(pending(&store).and_then(|start| start.chat), Some(chat()));
    assert!(starts.has_changed().unwrap());
    let destination = Start { call: "toolu_f".into(), target: Target::Workspace(lisbon_id()) };
    assert_eq!(store.list_related_records(&caller).unwrap().starts, [destination]);
}

/// From the chat that asked for it, under the ID that finds its follow, in the commit that clears what the start would
/// send, so a restart either finds it in the chat's queue or carries the start on.
#[test]
fn its_prompt_goes_from_the_asking_chat_as_what_the_start_would_send_is_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let (sent, judged) = store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap();

    assert!(sent);
    assert_eq!(judged.chats, [(chat(), "w-lisbon".into())].into(), "its own task doesn't know yet");
    let [prompt] = store.saved_schedule(&chat()).unwrap().queue.try_into().unwrap();
    assert_eq!((prompt.id, prompt.disposition), (start().prompt_id(), Disposition::Pending));
    assert_eq!(prompt.prompt.text, "Make the build faster");
    assert_eq!(prompt.from, PromptFrom::Chat { chat: "s".into() });
    assert_eq!(pending(&store), None);
}

/// As when the person archived the workspace meanwhile, which cleared it.
#[test]
fn nothing_is_kept_for_a_start_that_has_gone_or_isnt_the_follows() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);

    let another = store.send_start_prompt(&lisbon_id(), &"f-other".into()).unwrap().0;
    archive(&store);
    let chat_kept = store.start_chat_made(&lisbon_id(), &"f".into(), &chat()).unwrap();
    let sent = store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap().0;

    assert!(!another && chat_kept.is_none() && !sent);
    assert_eq!(store.chat(&chat()).unwrap().started_by, lisbon().started_by, "as it was kept");
    assert!(store.read_events(&chat(), Seq::FIRST, 10, u64::MAX, false).unwrap().is_empty());
}

/// Only a ready one, which the next hub carries on once it serves. One being made is the next hub's to remove.
#[test]
fn a_start_is_carried_on_by_the_next_hub_once_its_workspace_is_ready_and_until_its_prompt_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());

    let making = store.ready_starts().unwrap();
    made(&store);
    let ready = store.ready_starts().unwrap();
    with_its_chat(&store);
    store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap();
    let sent = store.ready_starts().unwrap();

    assert_eq!((making, ready, sent), (vec![], vec![lisbon_id()], vec![]));
}

#[test]
fn a_start_cannot_send_to_an_agent_that_replaced_the_one_it_claimed() {
    let dir = tempfile::tempdir().unwrap();
    let store = started(dir.path());
    with_its_chat(&store);
    store
        .holding_writes()
        .execute("UPDATE chat_execution SET agent='codex' WHERE chat_id=?", [chat().as_str()])
        .unwrap();

    let result = store.send_start_prompt(&lisbon_id(), &"f".into());

    assert!(matches!(result, Err(crate::store::StoreError::NotFound { .. })));
    assert!(store.saved_schedule(&chat()).unwrap().queue.is_empty());
    assert!(pending(&store).is_some(), "the caller can still end the follow");
}
