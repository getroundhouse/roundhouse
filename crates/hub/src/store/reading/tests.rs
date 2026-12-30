use std::sync::Arc;
use std::time::Instant;

use protocol::event::TurnOutcome;
use protocol::model::Rev;

use super::*;
use crate::store::Scan;
use crate::store::follows::scripted::turn_ended;
use crate::store::tests::{open_in, store_with_chat};

impl Store {
    pub(crate) fn reply_seq(&self, id: &protocol::model::ChatId) -> Seq {
        use crate::store::{OneValue, lock, seq_of};
        lock(&self.reader)
            .query_row("SELECT reply_seq FROM chats WHERE id=?", [id.as_str()], |row| seq_of(row, OneValue))
            .unwrap()
    }
}

fn read(store: &Store) -> Seq {
    use crate::store::{OneValue, lock, seq_of};
    lock(&store.reader).query_row("SELECT read_seq FROM chats WHERE id='s'", [], |row| seq_of(row, OneValue)).unwrap()
}

fn unread(store: &Store) -> bool {
    read(store) < store.reply_seq(&"s".into())
}

fn turn(store: &Store, number: u64) -> Seq {
    let mut result = turn_ended(TurnOutcome::Success);
    let protocol::worker::executions::WorkerEvent::TurnEnded { turn, .. } = &mut result else { panic!() };
    turn.number = number;
    store.hears("s", result);
    store.diagnostic_chat("s".into()).unwrap().last_seq
}

#[test]
fn the_end_of_a_turn_is_an_unread_reply_until_its_marked_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    assert!(!unread(&store), "a new session has no reply");

    let reply = turn(&store, 1);

    assert_eq!(store.reply_seq(&"s".into()), reply);
    assert!(unread(&store));
    let read = store.mark_read(&"s".into(), reply).unwrap();
    assert!(read);
    assert!(!unread(&store));
}

#[test]
fn marking_read_never_reaches_a_reply_still_to_come() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    turn(&store, 1);

    store.mark_read(&"s".into(), Seq::new(u64::MAX)).unwrap();
    assert!(!unread(&store), "read as far as it goes");
    let next = turn(&store, 2);

    assert_eq!(store.reply_seq(&"s".into()), next);
    assert!(unread(&store));
}

#[test]
fn marking_read_only_moves_forward() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let first = turn(&store, 1);
    let second = turn(&store, 2);
    store.mark_read(&"s".into(), second).unwrap();

    let earlier = store.mark_read(&"s".into(), first).unwrap();

    assert!(!earlier);
    assert_eq!(read(&store), second);
}

#[test]
fn marking_unread_brings_back_only_the_newest_reply() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    assert!(!store.mark_unread(&"s".into()).unwrap(), "there's no reply to mark");
    turn(&store, 1);
    let newest = turn(&store, 2);
    store.mark_read(&"s".into(), newest).unwrap();

    let changed = store.mark_unread(&"s".into()).unwrap();

    assert!(changed);
    assert!(unread(&store));
    assert_eq!(read(&store).get(), newest.get() - 1);
    assert!(!store.mark_unread(&"s".into()).unwrap(), "it's unread already");
    assert!(store.mark_read(&"s".into(), newest).unwrap(), "and it can be read again");
}

/// A client only takes a copy with a newer revision, so each change has to move it.
#[test]
fn each_change_to_how_far_its_read_moves_its_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let reply = turn(&store, 1);
    let rev = |store: &Store| store.chat(&"s".into()).unwrap().rev;
    let replied = rev(&store);

    store.mark_read(&"s".into(), reply).unwrap();
    let read = rev(&store);
    store.mark_unread(&"s".into()).unwrap();
    let unread = rev(&store);

    assert!(replied > Rev::new(1) && read > replied && unread > read);
    assert_eq!(store.current_rev().unwrap(), unread);
}

#[test]
fn marking_a_chat_that_doesnt_exist_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());

    let missing = store.mark_read(&"nope".into(), Seq::new(1)).map(|_| ()).unwrap_err();

    assert!(matches!(missing, StoreError::NotFound { kind: "chat", .. }));
}

#[test]
fn reply_identity_survives_other_edits_and_reading_retires_it_even_after_manual_unread() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    let needs = || store.chat_needs(&scan).unwrap();
    let before = needs();
    assert!(before.chats.is_empty());
    let id = protocol::model::ChatId::from("s");
    let first = turn(&store, 1);
    let waiting = needs();
    assert_eq!(waiting.chats[&id].workspace_label, "alder");
    assert!(waiting.chats[&id].unread_since.unwrap() > before.through);
    store.set_draft(&id, &protocol::model::DraftToKeep::new("edit"), None).unwrap();
    assert_eq!(needs().chats, waiting.chats);
    let second = turn(&store, 2);
    store.mark_read(&id, first).unwrap();
    assert!(needs().chats[&id].unread_since.unwrap() > waiting.through);
    store.mark_read(&id, second).unwrap();
    store.mark_unread(&id).unwrap();
    assert!(unread(&store));
    assert!(needs().chats.is_empty());
}

#[test]
fn reading_a_failure_leaves_its_reason_until_work_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_chat(dir.path());
    let deadline = Arc::new(Instant::now() + waiting::LIMIT);
    let scan = Scan::new(&deadline);
    store.hears("s", turn_ended(TurnOutcome::Error));
    let failed = store.chat_needs(&scan).unwrap();
    drop(store);
    let store = open_in(dir.path());
    assert_eq!(store.chat_needs(&scan).unwrap().chats, failed.chats);
    let id = "s".into();
    store.mark_read(&id, store.reply_seq(&id)).unwrap();
    let read = store.chat_needs(&scan).unwrap();
    assert!(read.chats[&id].unread_since.is_none());
    assert!(read.chats[&id].stopped_since.is_some());
    assert_eq!(read.chats[&id].stopped_since, failed.chats[&id].stopped_since);
    let mut next = hub_scheduling::testing::running();
    next.foreground = protocol::worker::executions::Foreground::Running { turn: 2 };
    store.hears("s", protocol::worker::executions::WorkerEvent::ExecutionChanged(Box::new(next)));
    assert!(store.chat_needs(&scan).unwrap().chats.is_empty());
}
