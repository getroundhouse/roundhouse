#![cfg(test)]

use client_core::{Connection, FileToSend, FilesFor};
use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Context, TestAppContext, Window};
use protocol::attachment::{Attachment, MediaType};
use protocol::client::chats::ChatsClient;
use protocol::event::EventBody;
use protocol::model::{ChatId, DraftToKeep};
use protocol::prompt::Prompt;
use test_hub::events::{first_turn, text, user_prompt};
use test_hub::{TestHub, Turn, rename_chat};

use crate::support::{Ui, pencil, sidebar_row, wait_until};

fn kept(client: &Connection, chat: &ChatId) -> String {
    test_hub::composer_draft(client, chat).draft.text
}

fn kept_files(client: &Connection, chat: &ChatId) -> Vec<Attachment> {
    test_hub::composer_draft(client, chat).draft.files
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
    let chat = hub.chat(&drafted, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&drafted) && ui.pane().is_some());
    ui.wait_for_editable_draft();
    ui.attach_a_file("build.log", "error at line 42\n");
    ui.input("half");
    ui.wait("the hub to keep it", |_| {
        kept(&client, &chat) == "half" && names(&kept_files(&client, &chat)) == ["build.log"]
    });
    // Made last, so it shows when the app opens again, and the other's files come back as it's opened.
    hub.advance_clock(1_000);
    ui.open_new_workspace();
    ui.click("new-workspace-empty");
    let newest = ui.wait_for_a_new_workspace(1);

    ui.open_again_on();

    ui.wait("the newest workspace", |ui| ui.view().selected() == Some(&newest));
    assert!(ui.visible(pencil(&drafted)), "its row says so before it's opened");
    ui.cx.update_window(ui.handle, |_, window, cx| window.click(sidebar_row(&drafted), cx)).unwrap();
    ui.wait_a_task_at_a_time("the draft before its file comes back", |ui| {
        ui.pane().is_some() && ui.composer_text() == "half"
    });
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

fn kept_once_there(ui: &mut Ui<'_>, client: &Connection, chat: &ChatId, name: &str) -> Attachment {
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
    hub.chat(&workspace, Turn::Idle, Vec::new());
    let closing = hub.chat(&workspace, Turn::Idle, first_turn(user_prompt("hi"), [text("m1", "hi")]));
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.show_chat_for_editing(&closing);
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
    ui.wait("the hub to let go of the one on its way", |_| hub.attachments().count_in_chat(&closing) == 0);
}

/// Another client changes the draft, as when the phone takes over from the Mac. Showing a chat that took a change
/// doesn't keep it again, so the change isn't undone.
#[gpui_kit::test]
fn a_change_made_elsewhere_to_a_chats_draft_shows_in_it_whether_its_showing_or_not(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let elsewhere = hub.connect("elsewhere").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.input("typed here");
    ui.view().drafts().flushed().recv().unwrap();

    test_hub::save_composer(&elsewhere, &chat, DraftToKeep::new("typed elsewhere"));

    ui.wait("what was typed elsewhere", |ui| ui.composer_text() == "typed elsewhere");
    ui.input(" and here");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(kept(&elsewhere, &chat), "typed elsewhere and here", "typing here carries on from it");
    test_hub::save_composer(&elsewhere, &chat, DraftToKeep::default());
    ui.wait("the composer to empty, as sending it elsewhere does", |ui| ui.composer_text().is_empty());

    let file = FileToSend::checked("build.log", MediaType::Text, b"error at line 42\n".to_vec()).unwrap();
    let id = file.attachment.id.clone();
    elsewhere.attachment_add(&chat, &id, &file.attachment.name, file.attachment.media_type, file.data).unwrap();
    test_hub::save_composer(
        &elsewhere,
        &chat,
        DraftToKeep { text: "look".to_string(), files: vec![id], ..Default::default() },
    );

    ui.wait("the file attached elsewhere", |ui| ui.composer_text() == "look" && ui.attached() == ["build.log"]);
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |p, cx| p.composer().update(cx, |c, cx| c.set_selected_range(0..0, cx)));
    test_hub::save_composer(&elsewhere, &chat, DraftToKeep::new("look"));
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
    test_hub::save_composer(&elsewhere, &chat, DraftToKeep::new("typed elsewhere while it hid"));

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
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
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

    assert_eq!(client.send(rename_chat(&chat, "Renamed elsewhere")).wait(), Ok(Ok(())));

    let title = |ui: &Ui<'_>| ui.cx.read_entity(&pane, |p, _| p.chat().unwrap().meta.title.clone());
    ui.wait("the pane to hear of it", |ui| title(ui).is_some_and(|title| title.as_str() == "Renamed elsewhere"));
    assert_eq!(ui.composer_text(), "typed here, and being composed");
}

#[gpui_kit::test]
fn a_draft_changed_elsewhere_as_the_chat_showing_closes_brings_each_file_once(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let showing = hub.chat(&workspace, Turn::Idle, Vec::new());
    let next = hub.chat(&workspace, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui.show_chat_for_editing(&next);
    ui.attach_a_file("build.log", "error at line 42\n");
    ui.input("look");
    ui.view().drafts().flushed().recv().unwrap();
    ui.show_chat(&showing);
    let files = kept_files(&client, &next).into_iter().map(|file| file.id).collect();
    let list = ui.view().hub().chat_list(&workspace);

    test_hub::save_composer(
        &client,
        &next,
        DraftToKeep { text: "look at this".to_string(), files, ..Default::default() },
    );
    client.send(|api: protocol::client::chats::ChatsClient| api.close(showing.clone(), false)).wait().unwrap().unwrap();
    wait_until("client-core to hear the chat closed", || {
        list.fresh().unwrap().is_some_and(|list| !list.chats.iter().any(|row| row.id == showing && row.is_open()))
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
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    // Here, since nothing may run on the main thread just before the hub's replies are held.
    ui.wait_for_the_sidebar_of_changes();
    ui.input("typed here");
    let drafts = ui.view().drafts();
    drafts.flushed().recv().unwrap();
    test_hub::save_composer(&client, &chat, DraftToKeep::new("typed elsewhere"));
    // Nothing has run on the main thread since, so the pane hasn't seen it.
    let api = ui.view().hub().client::<protocol::client::chat_drafts::ChatDraftsClient>();
    let composer = client_core::ListWatch::new(api.composer(chat.clone()));
    wait_until("client-core to hear of the change", || {
        composer.fresh().unwrap().is_some_and(|s| s.draft.text == "typed elsewhere")
    });

    hub.wire().held_replies.hold();
    let file = FileToSend::checked("notes.txt", MediaType::Text, b"a line".to_vec()).unwrap();
    drafts.attach(FilesFor::Chat(chat), file);
    ui.frame();
    assert_eq!(ui.composer_text(), "typed here", "held back while the file is on its way");
    hub.wire().held_replies.let_go();

    ui.wait("what was typed elsewhere", |ui| ui.composer_text() == "typed elsewhere");
}

#[gpui_kit::test]
fn a_draft_goes_with_its_chat_even_when_that_is_deleted_before_the_first_list(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let workspace = hub.workspace(&hub.project("signals"), "ledger");
    let [linked, listed] = ["for the linked chat", "for the listed chat"].map(|text| {
        let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
        hub.set_draft(&chat, DraftToKeep { text: text.into(), ..DraftToKeep::default() });
        chat
    });
    let list = hub.wire().hold_seven_requests("Chats.list");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, |p, cx| p.go_to_chat(linked.clone(), None, cx));
    ui.wait("the linked chat's draft", |ui| ui.composer_text() == "for the linked chat" && ui.on("send"));

    let other = hub.connect("phone").unwrap();
    other.send(|api: ChatsClient| api.close(linked, false)).wait().unwrap().unwrap();
    ui.wait("the chat to go", |ui| ui.cx.read_entity(&pane, |p, _| p.active.is_none()));
    assert_eq!(ui.composer_text(), "");
    list.let_go();
    ui.wait("the other chat's draft", |ui| !ui.composer_text().is_empty() && ui.on("send"));
    ui.wait_for_hub_work();
    assert_eq!(ui.composer_text(), "for the listed chat");
    assert_eq!(kept(&other, &listed), "for the listed chat");
}
