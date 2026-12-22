#![cfg(test)]

use client_core::{Connection, FileToSend, FilesFor};
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, TestAppContext, Window};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::titles::RenameOutcome;
use protocol::event::EventBody;
use protocol::model::{DraftToKeep, SessionId, SessionStatus};
use protocol::prompt::Prompt;
use test_hub::events::{first_turn, text, user_prompt};
use test_hub::{TestHub, rename_chat};

use crate::support::{Ui, pencil, sidebar_row, wait_until};

fn kept(client: &Connection, chat: &SessionId) -> String {
    test_hub::listed_session(client, chat).draft.text
}

fn kept_files(client: &Connection, chat: &SessionId) -> Vec<Attachment> {
    test_hub::listed_session(client, chat).draft.files
}

fn names(files: &[Attachment]) -> Vec<&str> {
    files.iter().map(|file| file.name.as_str()).collect()
}

/// The composer, and so what's kept, empties as the prompt goes, before the hub has recorded it.
#[gpui_kit::test]
fn whats_typed_and_attached_is_there_when_the_app_opens_again_with_whats_typed_since_until_its_sent(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let drafted = hub.workspace(&project, "drafted");
    let chat = hub.chat(&drafted, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&drafted) && ui.pane().is_some());
    ui.attach_a_file("build.log", "error at line 42\n");
    ui.input("half");
    ui.wait("the hub to keep it", |_| {
        kept(&client, &chat) == "half" && names(&kept_files(&client, &chat)) == ["build.log"]
    });
    // Made last, so it shows when the app opens again, and the other's files come back as it's opened.
    hub.advance_clock(1_000);
    ui.open_new_workspace();
    ui.click("new-workspace-create");
    let newest = ui.wait_for_a_new_workspace(1);

    ui.open_again_on();

    ui.wait("the newest workspace", |ui| ui.view().selected() == Some(&newest));
    assert!(ui.visible(pencil(&drafted)), "its row says so before it's opened");
    // Before anything else runs, so its file is still on its way back.
    ui.cx.update_window(ui.handle, |_, window, cx| window.click(sidebar_row(&drafted), cx)).unwrap();
    ui.cx.update_window(ui.handle, |_, window, cx| window.input(" a thought", cx)).unwrap();
    assert_eq!((ui.composer_text(), ui.attached()), ("half a thought".to_string(), vec![]), "what was typed is back");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept(&client, &chat), "half a thought", "what's typed as the file comes back is kept");
    assert_eq!(names(&kept_files(&client, &chat)), ["build.log"], "the draft goes on naming the file");
    ui.wait("the file to come back", |ui| ui.attached() == ["build.log"]);
    ui.input(" and more");
    assert_eq!(ui.composer_text(), "half a thought and more", "it's ready to say more");

    ui.press("enter");

    ui.wait("sending it to empty what's kept", |_| {
        kept(&client, &chat).is_empty() && kept_files(&client, &chat).is_empty()
    });
    let mut carried = None;
    ui.wait("the prompt", |ui| {
        carried = ui.events().into_iter().find_map(|e| match e.body {
            EventBody::UserPrompt { prompt: Prompt { files: attachments, .. }, .. } => Some(attachments),
            _ => None,
        });
        carried.is_some()
    });
    assert_eq!(names(&carried.unwrap()), ["build.log"], "the prompt carries it");
}

fn kept_once_there(ui: &mut Ui<'_>, client: &Connection, chat: &SessionId, name: &str) -> Attachment {
    let mut found = None;
    ui.wait(&format!("the hub to keep {name}"), |_| {
        found = kept_files(client, chat).into_iter().find(|file| file.name == name);
        found.is_some()
    });
    found.unwrap()
}

/// A chat nothing was sent in goes altogether, so this one has a prompt in it.
#[gpui_kit::test]
fn a_file_taken_out_or_whose_chat_closes_is_let_go_of_even_one_still_on_its_way(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let closing = hub.chat(&workspace, SessionStatus::Idle, first_turn(user_prompt("hi"), [text("m1", "hi")]));
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.show_chat(&closing);
    ui.attach_a_file("taken-out.log", "error at line 42\n");
    let taken_out = kept_once_there(&mut ui, &client, &closing, "taken-out.log");

    ui.remove_attached(&taken_out.id);

    assert_eq!(ui.attached(), Vec::<String>::new());
    let gone = |file: &Attachment| client.attachment_read(&closing, &file.id).is_err();
    ui.wait("the hub to let go of the file taken out", |_| gone(&taken_out));
    assert_eq!(kept_files(&client, &closing), [], "nothing's kept once it's taken out");
    ui.attach_a_file("build.log", "error at line 42\n");
    let left_in = kept_once_there(&mut ui, &client, &closing, "build.log");
    // Large, so it's still on its way as the chat closes.
    ui.attach_a_file("large.log", &"error at line 42\n".repeat(1_000_000));

    ui.close_from_tab(&closing);

    ui.wait("the hub to let go of the file left in", |_| gone(&left_in));
    assert_eq!(kept_files(&client, &closing), [], "nothing's kept once its chat closes");
    // The hub can be done before the app hears the chat has closed.
    ui.wait("another chat to show", |ui| ui.active_chat() != closing);
    assert_eq!(ui.attached(), Vec::<String>::new(), "they don't go to the chat that shows instead");
    ui.view().drafts().flushed().recv().unwrap();
    ui.wait("the hub to let go of the one on its way", |_| hub.attachments().count_in_session(&closing) == 0);
}

/// Another client changes the draft, as when the phone takes over from the Mac. Showing a chat that took a change
/// doesn't keep it again, so the change isn't undone.
#[gpui_kit::test]
fn a_change_made_elsewhere_to_a_chats_draft_shows_in_it_whether_its_showing_or_not(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let elsewhere = hub.connect("elsewhere").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.input("typed here");
    ui.view().drafts().flushed().recv().unwrap();

    elsewhere.session_draft(&chat, &DraftToKeep::new("typed elsewhere"), None).unwrap();

    ui.wait("what was typed elsewhere", |ui| ui.composer_text() == "typed elsewhere");
    ui.input(" and here");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept(&elsewhere, &chat), "typed elsewhere and here", "typing here carries on from it");
    elsewhere.session_draft(&chat, &DraftToKeep::default(), None).unwrap();
    ui.wait("the composer to empty, as sending it elsewhere does", |ui| ui.composer_text().is_empty());

    let file = FileToSend::checked("build.log", MediaType::Text, b"error at line 42\n".to_vec()).unwrap();
    let id = file.attachment.id.clone();
    elsewhere.attachment_add(&chat, &id, &file.attachment.name, file.attachment.media_type, file.data).unwrap();
    elsewhere
        .session_draft(&chat, &DraftToKeep { text: "look".to_string(), files: vec![id], ..Default::default() }, None)
        .unwrap();

    ui.wait("the file attached elsewhere", |ui| ui.composer_text() == "look" && ui.attached() == ["build.log"]);
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |p, cx| p.composer().update(cx, |c, cx| c.set_selected_range(0..0, cx)));
    elsewhere.session_draft(&chat, &DraftToKeep::new("look"), None).unwrap();
    ui.wait("the file to go, taken out elsewhere", |ui| ui.attached().is_empty());
    assert_eq!(ui.composer_text(), "look");
    let cursor = ui.cx.read_entity(&pane, |p, cx| p.composer().read(cx).cursor());
    assert_eq!(cursor, 0, "what's typed is left as it is, cursor and all");

    ui.press("secondary-a");
    ui.input("typed here before it hid");
    ui.press("secondary-t");
    ui.wait("the new chat to show", |ui| ui.active_chat() != chat);
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept(&elsewhere, &chat), "typed here before it hid");
    elsewhere.session_draft(&chat, &DraftToKeep::new("typed elsewhere while it hid"), None).unwrap();

    ui.show_chat(&chat);
    ui.frame();

    ui.wait("what was typed elsewhere while it hid", |ui| ui.composer_text() == "typed elsewhere while it hid");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept(&elsewhere, &chat), "typed elsewhere while it hid", "showing it didn't keep it again");
}

/// Text an input method is still composing isn't handed over until it's done, so the composer can say more than the
/// hub has.
#[gpui_kit::test]
fn a_record_that_changes_for_something_else_leaves_the_composer_as_it_is(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connector_with_seven()(&"test".into()).unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.input("typed here");
    ui.view().drafts().flushed().recv().unwrap();
    ui.open_again_on();
    ui.wait("what was typed", |ui| ui.pane().is_some() && ui.composer_text() == "typed here");
    // As text being composed is put in, without a change for the pane to hand over.
    let pane = ui.pane().unwrap();
    let composing = |p: &mut WorkspacePane, window: &mut Window, cx: &mut Context<WorkspacePane>| {
        p.composer().update(cx, |c, cx| c.set_value("typed here, and being composed", window, cx));
    };
    ui.cx.update_window(ui.handle, |_, window, cx| pane.update(cx, |p, cx| composing(p, window, cx))).unwrap();

    assert_eq!(client.send(rename_chat(&chat, "Renamed elsewhere")).wait(), Ok(RenameOutcome::Renamed));

    let title = |ui: &Ui<'_>| ui.cx.read_entity(&pane, |p, _| p.session().unwrap().title.clone());
    ui.wait("the pane to hear of it", |ui| title(ui).is_some_and(|title| title.as_str() == "Renamed elsewhere"));
    assert_eq!(ui.composer_text(), "typed here, and being composed");
}

/// The same change to the records closes the chat that showed.
#[gpui_kit::test]
fn a_draft_changed_elsewhere_as_the_chat_showing_closes_brings_each_file_once(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let showing = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let next = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.show_chat(&next);
    ui.attach_a_file("build.log", "error at line 42\n");
    ui.input("look");
    ui.view().drafts().flushed().recv().unwrap();
    ui.show_chat(&showing);
    let files = kept_files(&client, &next).into_iter().map(|file| file.id).collect();
    let records = ui.view().feed().unwrap();

    client
        .session_draft(&next, &DraftToKeep { text: "look at this".to_string(), files, ..Default::default() }, None)
        .unwrap();
    client.session_close(&showing).unwrap();
    // Both in client-core before the pane hears of either.
    wait_until("client-core to hear of both", || {
        let sessions: Vec<_> = records.snapshot().every_session().cloned().collect();
        // Or gone, as a chat nothing was sent in goes as it closes.
        let closed = !sessions.iter().any(|s| s.id == showing && s.closed_at_ms.is_none());
        closed && sessions.iter().any(|s| s.id == next && s.draft.text == "look at this")
    });

    ui.wait("the change, in the chat that shows next", |ui| {
        ui.active_chat() == next && ui.composer_text() == "look at this"
    });
    assert_eq!(ui.attached(), ["build.log"]);
}

/// The hub telling of a change before its reply to one of this app's drafts can't be made to happen, so a file handed
/// over alone stands in for that draft.
#[gpui_kit::test]
fn a_change_made_elsewhere_while_something_from_here_is_on_its_way_shows_once_its_arrived(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    // Here, since nothing may run on the main thread just before the hub's replies are held.
    ui.wait_for_the_sidebar_of_changes();
    ui.input("typed here");
    let drafts = ui.view().drafts();
    drafts.flushed().recv().unwrap();
    client.session_draft(&chat, &DraftToKeep::new("typed elsewhere"), None).unwrap();
    // Nothing has run on the main thread since, so the pane hasn't seen it.
    let records = ui.view().feed().unwrap();
    let draft_in =
        |records: &client_core::RecordsFeed| records.snapshot().session(&chat).map_or_default(|s| s.draft.text.clone());
    wait_until("client-core to hear of the change", || draft_in(&records) == "typed elsewhere");

    hub.wire().held_replies.hold();
    let file = FileToSend::checked("notes.txt", MediaType::Text, b"a line".to_vec()).unwrap();
    drafts.attach(FilesFor::Chat(chat), file);
    let heard = |ui: &Ui<'_>| ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.session().unwrap().draft.text.clone());
    ui.wait("the pane to hear of it", |ui| heard(ui) == "typed elsewhere");
    assert_eq!(ui.composer_text(), "typed here", "held back while the file is on its way");
    hub.wire().held_replies.let_go();

    ui.wait("what was typed elsewhere", |ui| ui.composer_text() == "typed elsewhere");
}
