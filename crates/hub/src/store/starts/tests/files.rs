//! A start's files wait in its record until its prompt is queued, when they become its chat's, and each way the start
//! ends, or its prompt is taken out of the queue, returns them for the hub to let go of.

use protocol::model::{AttachmentId, SessionId};

use super::started::{
    archive, chat, lisbon_id, made, notes, pending, start, started_carrying_notes, with_its_chat,
    with_its_prompt_queued,
};
use crate::attachment_files::FileFor;
use crate::store::{Ended, FilesLetGo, Judged, Store, lock};

#[test]
fn its_files_become_its_chats_as_its_prompt_is_queued_carrying_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = started_carrying_notes(dir.path());
    with_its_chat(&store);
    assert_eq!(pending(&store).map(|start| start.files), Some(vec![notes()]));

    let queued = store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap().expect("its start is there");

    let [prompt] = queued.session.queued.as_slice() else { panic!("{:?}", queued.session.queued) };
    assert_eq!(prompt.prompt.files, [notes()]);
    assert_eq!(store.attachment(&chat(), &notes().id).unwrap(), Some(notes()));
    let kept_for = FileFor::Session(chat());
    assert!(!store.added_by_agent(&kept_for, &notes().id).unwrap(), "as a person's, which is let go of");
}

/// As when the person archived the workspace meanwhile.
#[test]
fn a_start_that_has_gone_gives_its_chat_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let store = started_carrying_notes(dir.path());
    with_its_chat(&store);
    archive(&store, Ended::Done);

    let queued = store.queue_start_prompt(&lisbon_id(), &"f".into()).unwrap();

    assert!(queued.is_none());
    assert_eq!(store.attachment(&chat(), &notes().id).unwrap(), None);
}

/// As a hub from before a start carried files wrote it.
#[test]
fn a_start_kept_without_files_carries_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = started_carrying_notes(dir.path());
    let kept = r#"{"follow":"f","prompt":"Make the build faster","agent":"claude"}"#;
    lock(&store.writer).execute("UPDATE workspaces SET start = ? WHERE id = ?", [kept, lisbon_id().as_str()]).unwrap();

    assert_eq!(pending(&store), Some(start()));
}

/// The folder of a start cleared before its prompt was queued, with what its chat may have been given.
fn its_folder(chat: Option<SessionId>) -> FilesLetGo {
    let ids: Vec<AttachmentId> = vec![notes().id];
    FilesLetGo { starts: vec![lisbon_id()], chats: chat.into_iter().map(|chat| (chat, ids.clone())).collect() }
}

/// The files of its chat, once the prompt that named them is taken out of its queue.
fn its_chats() -> FilesLetGo {
    FilesLetGo { starts: Vec::new(), chats: vec![(chat(), vec![notes().id])] }
}

/// The person stopped following the start.
fn unfollowed(store: &Store) {
    store.call_off_session_follow(&"s".into(), &"f".into(), 5).unwrap().expect("followed");
}

/// Each end's name, where it starts from, what ends it, and what it lets go of.
type End = (&'static str, fn(&Store), fn(&Store) -> Judged, FilesLetGo);

/// Each end, from where it can be, and some once the person stopped following it, which changes nothing but that
/// archiving it once its prompt is queued leaves the prompt queued, and its files the chat's.
fn ends() -> [End; 12] {
    let queued: fn(&Store) = with_its_prompt_queued;
    let archived: fn(&Store) -> Judged = |store| archive(store, Ended::Done);
    let closed: fn(&Store) -> Judged = |store| store.set_session_closed(&chat(), Some(5)).unwrap().1;
    let removed: fn(&Store) -> Judged = |store| store.unqueue_prompt(&chat(), &start().prompt_id()).unwrap().told;
    [
        ("not made", |_| {}, |store| store.discard_workspace(&lisbon_id(), "no").unwrap().1, its_folder(None)),
        ("chat not started", made, |store| store.chat_not_started(&lisbon_id(), "no").unwrap(), its_folder(None)),
        (
            "settings refused",
            with_its_chat,
            |store| store.start_settings_refused(&lisbon_id(), &chat(), "no").unwrap(),
            its_folder(Some(chat())),
        ),
        ("archived before its chat", made, archived, its_folder(None)),
        (
            "archived before its chat, unfollowed",
            |store| {
                made(store);
                unfollowed(store);
            },
            archived,
            its_folder(None),
        ),
        ("archived before its prompt", with_its_chat, archived, its_folder(Some(chat()))),
        ("chat closed before its prompt", with_its_chat, closed, its_folder(Some(chat()))),
        (
            "chat deleted before its prompt",
            with_its_chat,
            |store| store.delete_unused_session(&chat()).unwrap().expect("unused").2,
            its_folder(Some(chat())),
        ),
        ("archived once queued", queued, archived, its_chats()),
        (
            "archived once queued, unfollowed",
            |store| {
                with_its_prompt_queued(store);
                unfollowed(store);
            },
            archived,
            FilesLetGo::default(),
        ),
        ("chat closed once queued", queued, closed, its_chats()),
        (
            "removed from the queue, unfollowed",
            |store| {
                with_its_prompt_queued(store);
                unfollowed(store);
            },
            removed,
            its_chats(),
        ),
    ]
}

#[test]
fn each_way_a_start_ends_lets_go_of_the_files_nothing_will_send() {
    for (end, before, ending, let_go) in ends() {
        let dir = tempfile::tempdir().unwrap();
        let store = started_carrying_notes(dir.path());
        before(&store);

        let judged = ending(&store);

        let prompt_stays = let_go == FilesLetGo::default();
        assert_eq!(judged.files, let_go, "{end}");
        assert_eq!(store.attachment(&chat(), &notes().id).unwrap().is_some(), prompt_stays, "{end}");
        assert_eq!(pending(&store), None, "{end}");
    }
}
