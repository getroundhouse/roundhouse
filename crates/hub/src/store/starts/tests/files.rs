//! A start's files wait in its record until its prompt is sent, when they become its chat's. Each way the start ends
//! before that returns them for the hub to let go of.

use protocol::attachment::Attachment;
use protocol::model::SessionId;

use super::started::{
    archive, chat, lisbon_id, made, notes, pending, start, started_carrying_notes, unfollow, with_its_chat,
};
use crate::attachment_files::FileFor;
use crate::store::{FilesLetGo, Judged, Store, lock};

#[test]
fn its_files_become_its_chats_as_its_prompt_is_sent_carrying_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = started_carrying_notes(dir.path());
    with_its_chat(&store);
    assert_eq!(pending(&store).map(|start| start.files), Some(vec![notes()]));

    let (sent, judged) = store.send_start_prompt(&lisbon_id(), &"f".into()).unwrap();

    assert!(sent);
    assert_eq!(judged.files, FilesLetGo { starts: vec![lisbon_id()], chats: Vec::new() }, "copied into the chat's");
    let [prompt] = store.saved_session(&chat()).unwrap().queue.try_into().unwrap();
    assert_eq!(prompt.prompt.files, [notes()]);
    assert_eq!(kept(&store), Some(notes()));
    let kept_for = FileFor::Session(chat());
    assert!(!store.added_by_agent(&kept_for, &notes().id).unwrap(), "as a person's, which is let go of");
    store.stops("s-lisbon");
    assert_eq!(kept(&store), Some(notes()), "the log still shows them");
}

fn kept(store: &Store) -> Option<Attachment> {
    store.attachment(&chat(), &notes().id).unwrap()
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

/// The folder of a start cleared before its prompt was sent, with what its chat may have been given.
fn its_folder(chat: Option<SessionId>) -> FilesLetGo {
    FilesLetGo { starts: vec![lisbon_id()], chats: chat.into_iter().map(|chat| (chat, vec![notes().id])).collect() }
}

/// Each end's name, where it starts from, what ends it, and whether its chat may have been given them.
type End = (&'static str, fn(&Store), fn(&Store) -> Judged, bool);

fn ends() -> [End; 7] {
    [
        ("not made", |_| {}, |store| store.discard_workspace(&lisbon_id(), "no").unwrap().1, false),
        ("chat not started", made, |store| store.chat_not_started(&lisbon_id(), "no").unwrap(), false),
        (
            "settings refused",
            with_its_chat,
            |store| store.start_settings_refused(&lisbon_id(), &chat(), "no").unwrap(),
            true,
        ),
        ("archived before its chat", made, archive, false),
        ("archived before its prompt", with_its_chat, archive, true),
        ("chat closed", with_its_chat, |store| store.closes("s-lisbon", true).told, true),
        ("chat deleted", with_its_chat, |store| store.delete_unused_session(&chat()).unwrap().expect("unused").2, true),
    ]
}

/// Whether or not the agent still follows it.
#[test]
fn each_way_a_start_ends_lets_go_of_the_files_nothing_will_send() {
    for (end, before, ending, to_its_chat) in ends() {
        for followed in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let store = started_carrying_notes(dir.path());
            before(&store);
            if !followed {
                unfollow(&store);
            }

            let judged = ending(&store);

            assert_eq!(judged.files, its_folder(to_its_chat.then(chat)), "{end}, followed: {followed}");
            assert_eq!(kept(&store), None, "{end}");
            assert_eq!(pending(&store), None, "{end}");
        }
    }
}
