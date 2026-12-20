//! A client reads back the files a draft names from where the hub keeps them: a chat's with the chat, the new-workspace
//! dialog's with the dialog.

use client_core::{CameBack, FilesFor, Hub};
use protocol::attachment::{Attachment, MediaType};
use protocol::model::SessionStatus;
use test_hub::TestHub;

fn kept(id: &str) -> Attachment {
    Attachment { id: id.into(), name: format!("{id}.txt"), media_type: MediaType::Text, size_bytes: 4 }
}

fn named(came_back: &CameBack) -> Vec<(&str, String)> {
    let files = came_back.files.iter();
    files.map(|file| (file.attachment.name.as_str(), String::from_utf8_lossy(&file.data).into_owned())).collect()
}

#[test]
fn a_chats_files_and_the_dialogs_are_each_read_from_where_the_hub_keeps_them() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.attachments().add_to_session(&chat, &kept("chat"), b"the chat's".to_vec());
    hub.attachments().add_to_draft(&kept("dialog"), b"the dialog's".to_vec());
    let client = Hub::caught_up_on(&hub.connect("test").unwrap());

    let chats = client.read_back(&FilesFor::Chat(chat), vec![kept("chat")]).came_back(&[kept("chat")]);
    let dialogs = client.read_back(&FilesFor::NewWorkspace, vec![kept("dialog")]).came_back(&[kept("dialog")]);

    assert_eq!(named(&chats.unwrap()), [("chat.txt", "the chat's".to_string())]);
    assert_eq!(named(&dialogs.unwrap()), [("dialog.txt", "the dialog's".to_string())]);
}

#[test]
fn one_the_hub_doesnt_have_is_said_by_name_and_the_rest_come_back_in_order() {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    hub.attachments().add_to_session(&chat, &kept("chat"), b"the chat's".to_vec());
    let client = Hub::caught_up_on(&hub.connect("test").unwrap());
    let waiting = [kept("gone"), kept("chat")];

    let came_back = client.read_back(&FilesFor::Chat(chat), waiting.to_vec()).came_back(&waiting).unwrap();

    assert_eq!(named(&came_back), [("chat.txt", "the chat's".to_string())]);
    let unread: Vec<String> = came_back.unread.iter().map(ToString::to_string).collect();
    assert_eq!(unread.len(), 1);
    assert!(unread[0].starts_with("Couldn't bring back gone.txt: "), "{unread:?}");
}
