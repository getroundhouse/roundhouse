#![cfg(test)]

use gpui_kit::{SharedString, TestAppContext};
use protocol::client::prompts::PromptsClient;
use protocol::client::queue::QueueRow;
use test_hub::{TestHub, Turn};

use crate::catching_up::{connect_again, wait_until_catching_up};
use crate::queue::{id, queued};
use crate::support::{Ui, one_chat, open_on_the_chat};

fn start_renaming(ui: &mut Ui<'_>, id: &str, title: &str) {
    ui.right_click(SharedString::from(id.to_string()));
    ui.wait("Rename in the menu", |ui| !ui.labelled("Rename…").is_empty());
    ui.click_label("Rename…");
    ui.input(title);
}

fn catching_up(ui: &mut Ui<'_>, held: &test_hub::HeldList) {
    held.hold();
    connect_again(ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
}

fn a_rename_waits(ui: &mut Ui<'_>, held: &test_hub::HeldList, title: impl Fn() -> Option<String>) {
    wait_until_catching_up(ui);
    if !ui.off("rename-confirm") {
        // Not off is either drawn on or not drawn at all, so it says which, and how the connection stood.
        let drawn = if ui.on("rename-confirm") { "drawn on" } else { "not drawn" };
        let records = ui.view().feed().is_some_and(|feed| feed.connected());
        panic!("Rename {drawn}; the records caught up: {records}; lists held: {}", held.held());
    }
    ui.press("enter");

    assert!(ui.has_dialog(), "Enter left the dialog open");
    assert!(title().is_none(), "nothing was asked");
    held.let_go();
    ui.wait("Rename to come on once it has caught up", |ui| !ui.off("rename-confirm"));
    ui.press("enter");
    ui.wait("the dialog to close", |ui| !ui.has_dialog());
    // It's asked on a separate thread, so the hub may not have it yet as the dialog closes.
    crate::support::wait_until("the hub to be asked to rename it", || title().as_deref() == Some("Kept while away"));
}

#[gpui_kit::test]
fn a_chat_s_rename_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let held = hub.wire().held_list.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    start_renaming(&mut ui, &format!("chat-{chat}"), "Kept while away");
    catching_up(&mut ui, &held);

    a_rename_waits(&mut ui, &held, || hub.meta(&chat).title.map(|t| t.as_str().to_owned()));
}

#[gpui_kit::test]
fn a_workspace_s_rename_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, Turn::Idle, Vec::new());
    let held = hub.wire().held_list.clone();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    start_renaming(&mut ui, &format!("workspace-{workspace}"), "Kept while away");
    catching_up(&mut ui, &held);

    a_rename_waits(&mut ui, &held, || {
        hub.workspaces().into_iter().find(|w| w.id == workspace)?.title.map(|t| t.as_str().to_owned())
    });
}

/// The workspace has no chat, so nothing else in the window changes to draw it again meanwhile.
#[gpui_kit::test]
fn rename_goes_off_once_the_link_stops_being_caught_up_after_connecting_was_shown(cx: &mut TestAppContext) {
    let test_hub = TestHub::new();
    let project = test_hub.project("signals");
    let workspace = test_hub.workspace(&project, "ledger");
    let held = test_hub.wire().held_list.clone();
    let mut ui = Ui::open_on(cx, &test_hub);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    start_renaming(&mut ui, &format!("workspace-{workspace}"), "Kept while away");
    assert!(ui.on("rename-confirm"), "while the hub is here");
    let hub = ui.view().hub().clone();

    // Drawn as Connecting shows, which is before the link has let go of the connection that had caught up.
    let link = hub.hold_the_link();
    held.hold();
    connect_again(&mut ui);
    assert!(ui.on("rename-confirm"), "the link hasn't let go yet");
    drop(link);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
    ui.frame();

    assert!(ui.off("rename-confirm"), "once the window has heard the link let go");
}

fn with_queue(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, QueueRow) {
    let (hub, chat) = one_chat(Turn::Idle, Vec::new());
    let prompt = crate::support::queued_prompt("queued-1", "say:first");
    let row = QueueRow::from(&prompt);
    hub.set_queue(&chat, vec![prompt], true);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait("the queue", |ui| ui.has(id("queued", &row)));
    (hub, ui, row)
}

fn edit(ui: &mut Ui<'_>, prompt: &QueueRow, text: &str) {
    ui.hover(id("queued", prompt));
    crate::queue::open_edit(ui, prompt);
    ui.press("secondary-a");
    ui.input(text);
}

#[gpui_kit::test]
fn a_queued_prompt_s_edit_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let (hub, mut ui, prompt) = with_queue(cx);
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    edit(&mut ui, &prompt, "say:kept while away");
    catching_up(&mut ui, &held);

    ui.press("enter");
    // The prompt's text shows in place of the editor once it closes.
    wait_until_catching_up(&mut ui);
    assert!(!ui.has(id("queued", &prompt)), "the editor stays open");
    assert_eq!(asked.count("Prompts.edit_queued"), 0, "nothing was asked");
    held.let_go();
    ui.wait("the pane to be back on the hub", |ui| !ui.off("send"));
    ui.press("enter");

    ui.wait("the editor to close", |ui| ui.has(id("queued", &prompt)));
    ui.wait("what was typed while the hub was away", |ui| queued(ui)[0].preview == "say:kept while away");
}

#[gpui_kit::test]
fn a_queued_prompt_keeps_my_edit_when_another_device_saved_first(cx: &mut TestAppContext) {
    let (hub, mut ui, prompt) = with_queue(cx);
    let other = hub.connector_with_seven_as("other")(&"desktop".into()).unwrap();
    let chat = ui.active_chat();
    ui.input("Draft");
    edit(&mut ui, &prompt, "Mine");

    let theirs = other.send(|api: PromptsClient| {
        api.edit_queued(chat, prompt.client_msg_id.clone(), prompt.revision, "Theirs".into())
    });
    assert_eq!(theirs.wait().unwrap(), Ok(1));
    ui.wait("the other device’s save", |ui| queued(ui)[0].preview == "Theirs");
    ui.press("enter");

    ui.wait("the conflict", |ui| ui.view().latest_error().is_some_and(|e| e.contains("queued prompt changed")));
    assert!(ui.visible(id("queued-editing", &prompt)));
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("Mine"));
    assert_eq!(ui.composer_text(), "Draft");
    ui.press("escape");
    assert_eq!(queued(&ui)[0].preview, "Theirs");
    edit(&mut ui, &prompt, "Both");
    ui.click("save-queued-edit");
    ui.wait("a fresh edit to save", |ui| queued(ui)[0].preview == "Both");
}

#[gpui_kit::test]
fn a_queue_save_keeps_words_typed_while_it_waited(cx: &mut TestAppContext) {
    let (hub, mut ui, prompt) = with_queue(cx);
    let held = hub.wire().hold_seven_requests("Prompts.edit_queued");
    edit(&mut ui, &prompt, "First");
    ui.press("enter");
    ui.wait("the first save", |_| held.held() == 1);

    ui.input(" and second");
    held.let_go();

    ui.wait("the first edit to save", |ui| queued(ui)[0].preview == "First" && ui.on("save-queued-edit"));
    ui.press("enter");
    ui.wait("both edits to save", |ui| queued(ui)[0].preview == "First and second");
}

#[gpui_kit::test]
fn a_queue_edit_reads_the_chosen_revision_and_never_edits_the_preview(cx: &mut TestAppContext) {
    let (hub, mut ui, prompt) = with_queue(cx);
    let other = hub.connector_with_seven_as("other")(&"desktop".into()).unwrap();
    let chat = ui.active_chat();
    assert_eq!(hub.asked().count("Prompts.read_queued"), 0);
    let held = hub.wire().hold_seven_requests("Prompts.read_queued");
    ui.hover(id("queued", &prompt));
    ui.click(id("edit-queued", &prompt));
    ui.wait("the editor to request the full prompt", |_| held.held() == 1);
    assert!(!ui.has("save-queued-edit"));

    let replacement = format!("Check twice.\n{}End.", "Keep these words. ".repeat(20));
    other
        .send(|api: PromptsClient| {
            api.edit_queued(chat, prompt.client_msg_id.clone(), prompt.revision, replacement.clone())
        })
        .wait()
        .unwrap()
        .unwrap();
    ui.wait("the other device's edit", |ui| queued(ui)[0].revision == 1);
    held.let_go();

    ui.wait("the stale edit to be refused", |ui| {
        ui.view().latest_error() == Some("That prompt changed or left the queue.")
    });
    assert!(!ui.has("save-queued-edit"));
    let revised = &queued(&ui)[0];
    assert!(!revised.preview.contains("End."));
    ui.hover(id("queued", revised));
    crate::queue::open_edit(&mut ui, revised);
    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()), Some(replacement));
}
