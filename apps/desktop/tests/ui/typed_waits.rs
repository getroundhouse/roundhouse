#![cfg(test)]

use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{QueuedPrompt, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};
use test_hub::TestHub;

use crate::catching_up::{connect_again, throughout};
use crate::support::{Ui, one_chat, open_on_the_chat};

fn start_renaming(ui: &mut Ui<'_>, id: &str, title: &str) {
    ui.right_click(SharedString::from(id.to_string()));
    ui.click_label("Rename…");
    ui.input(title);
}

fn catching_up(ui: &mut Ui<'_>, held: &test_hub::HeldList) {
    held.hold();
    connect_again(ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
}

fn a_rename_waits(ui: &mut Ui<'_>, held: &test_hub::HeldList, title: impl Fn() -> Option<String>) {
    throughout(ui, "Rename stays off while the connection catches up", |ui| {
        let off = ui.off("rename-confirm");
        if !off {
            // Not off is either drawn on or not drawn at all, so it says which, and how the connection stood.
            let drawn = if ui.on("rename-confirm") { "drawn on" } else { "not drawn" };
            let records = ui.view().feed().is_some_and(|feed| feed.connected());
            panic!("Rename {drawn}; the records caught up: {records}; lists held: {}", held.held());
        }
        off
    });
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
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let workspace = hub.workspaces()[0].id.clone();
    let held = hub.wire().held_list.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    start_renaming(&mut ui, &format!("chat-{chat}"), "Kept while away");
    catching_up(&mut ui, &held);

    a_rename_waits(&mut ui, &held, || {
        hub.sessions(&workspace).into_iter().find(|s| s.id == chat)?.title.map(|t| t.as_str().to_owned())
    });
}

#[gpui_kit::test]
fn a_workspace_s_rename_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    hub.chat(&workspace, SessionStatus::Idle, Vec::new());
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

#[gpui_kit::test]
fn a_queued_prompt_s_edit_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let prompt = QueuedPrompt {
        intent: None,
        client_msg_id: "queued-1".into(),
        prompt: Prompt::new("say:first"),
        from: PromptFrom::Person,
        compaction: None,
    };
    hub.update_session(&chat, |s| {
        s.queued = vec![prompt.clone()];
        s.queue_held = true;
    });
    let (held, asked) = (hub.wire().held_list.clone(), hub.asked());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let id = |name: &str| ElementId::Name(SharedString::from(format!("{name}-{}", prompt.client_msg_id)));
    ui.wait("the queue", |ui| ui.has(id("queued")));
    ui.hover(id("queued"));
    ui.click(id("edit-queued"));
    ui.press("secondary-a");
    ui.input("say:kept while away");
    catching_up(&mut ui, &held);

    ui.press("enter");
    // The prompt's text shows in place of the editor once it closes.
    throughout(&mut ui, "the editor stays open", |ui| !ui.has(id("queued")));
    assert_eq!(asked.count("session_change_queued"), 0, "nothing was asked");
    held.let_go();
    ui.wait("the pane to be back on the hub", |ui| !ui.off("send"));
    ui.press("enter");

    ui.wait("the editor to close", |ui| ui.has(id("queued")));
    // It's asked on a separate thread, so the hub may not have it yet as the editor closes.
    crate::support::wait_until("the hub to be asked for the change", || asked.count("session_change_queued") > 0);
    let changed = asked.last("session_change_queued").expect("the change was asked");
    assert_eq!(changed["text"], "say:kept while away", "what was typed while the hub was away");
}
