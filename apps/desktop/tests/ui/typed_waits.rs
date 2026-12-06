#![cfg(test)]

use client_core::fake_hub::World;
use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::model::{QueuedPrompt, SessionStatus};
use protocol::prompt::{Prompt, PromptFrom};

use crate::catching_up::{connect_again, throughout};
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

fn start_renaming(ui: &mut Ui<'_>, id: &str, title: &str) {
    ui.right_click(SharedString::from(id.to_string()));
    ui.click_label("Rename…");
    ui.input(title);
}

pub(crate) fn catching_up(ui: &mut Ui<'_>, held: &client_core::fake_hub::HeldList) {
    held.hold();
    connect_again(ui);
    crate::support::wait_until("the new connection's list to be held", || held.held() > 0);
}

fn a_rename_waits(
    ui: &mut Ui<'_>,
    world_asked: &client_core::fake_hub::Asked,
    held: &client_core::fake_hub::HeldList,
    method: &str,
) {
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
    assert_eq!(world_asked.count(method), 0, "nothing was asked");
    held.let_go();
    ui.wait("Rename to come on once it has caught up", |ui| !ui.off("rename-confirm"));
    ui.press("enter");
    ui.wait("the dialog to close", |ui| !ui.has_dialog());
    // It's asked on a separate thread, so the hub may not have it yet as the dialog closes.
    crate::support::wait_until("the hub to be asked to rename it", || world_asked.count(method) > 0);
    let asked = world_asked.last(method).expect("the rename was asked");
    assert_eq!(asked["title"], "Kept while away", "what was typed while the hub was away");
}

#[spec_link::spec(
    "hubs/connecting.md",
    "while-the-app-isn-t-connected-to-its-hub-what-you-type-waits-and-a-button-that-asks-the-hub-for-something-says-it-couldn-t"
)]
#[gpui_kit::test]
fn a_chat_s_rename_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let (_hub, mut ui) = open_on_the_chat(cx, world, &chat);
    start_renaming(&mut ui, &format!("chat-{chat}"), "Kept while away");
    catching_up(&mut ui, &held);

    a_rename_waits(&mut ui, &asked, &held, "session_rename");
}

#[spec_link::spec(
    "hubs/connecting.md",
    "while-the-app-isn-t-connected-to-its-hub-what-you-type-waits-and-a-button-that-asks-the-hub-for-something-says-it-couldn-t"
)]
#[gpui_kit::test]
fn a_workspace_s_rename_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the workspace", |ui| ui.pane().is_some());
    start_renaming(&mut ui, &format!("workspace-{workspace}"), "Kept while away");
    catching_up(&mut ui, &held);

    a_rename_waits(&mut ui, &asked, &held, "workspace_rename");
}

/// The workspace has no chat, so nothing else in the window changes to draw it again meanwhile.
#[gpui_kit::test]
fn rename_goes_off_once_the_link_stops_being_caught_up_after_connecting_was_shown(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    let held = world.held_list.clone();
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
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

#[spec_link::spec(
    "hubs/connecting.md",
    "while-the-app-isn-t-connected-to-its-hub-what-you-type-waits-and-a-button-that-asks-the-hub-for-something-says-it-couldn-t"
)]
#[gpui_kit::test]
fn a_queued_prompt_s_edit_keeps_what_s_typed_while_a_new_connection_catches_up(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let prompt = QueuedPrompt {
        client_msg_id: "queued-1".into(),
        prompt: Prompt::new("say:first"),
        from: PromptFrom::Person,
        compaction: None,
    };
    world.sessions[0].queued = vec![prompt.clone()];
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let (_hub, mut ui) = open_on_the_chat(cx, world, &chat);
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

/// What a click asks fails at once while the connection catches up, and says so. Nothing is lost, since nothing was
/// typed, so it can be pressed again once the connection has caught up, which asks the hub.
pub(crate) fn a_click_says_it_couldnt_and_can_be_pressed_again(
    ui: &mut Ui<'_>,
    asked: &client_core::fake_hub::Asked,
    held: &client_core::fake_hub::HeldList,
    press: impl Fn(&mut Ui<'_>),
    (method, couldnt): (&str, &str),
) {
    catching_up(ui, held);

    press(ui);

    ui.wait("it to say it couldn't", |ui| ui.view().error.as_deref().is_some_and(|error| error.starts_with(couldnt)));
    assert_eq!(asked.count(method), 0, "nothing was asked");
    held.let_go();
    ui.wait("the records to catch up", |ui| ui.view().feed().is_some_and(|feed| feed.connected()));
    press(ui);
    crate::support::wait_until("the hub to be asked", || asked.count(method) > 0);
}

#[spec_link::spec(
    "hubs/connecting.md",
    "while-the-app-isn-t-connected-to-its-hub-what-you-type-waits-and-a-button-that-asks-the-hub-for-something-says-it-couldn-t"
)]
#[gpui_kit::test]
fn stop_says_it_couldnt_while_a_new_connection_catches_up_and_can_be_pressed_again(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Running, Vec::new());
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let (_hub, mut ui) = open_on_the_chat(cx, world, &chat);
    let stop = SharedString::from("stop");
    ui.wait("the Stop button", |ui| ui.has(stop.clone()));

    a_click_says_it_couldnt_and_can_be_pressed_again(
        &mut ui,
        &asked,
        &held,
        |ui| ui.click(stop.clone()),
        ("session_cancel", "Couldn't stop the agent"),
    );
}

#[spec_link::spec(
    "hubs/connecting.md",
    "while-the-app-isn-t-connected-to-its-hub-what-you-type-waits-and-a-button-that-asks-the-hub-for-something-says-it-couldn-t"
)]
#[gpui_kit::test]
fn closing_a_terminals_tab_says_it_couldnt_while_a_new_connection_catches_up_and_can_be_pressed_again(
    cx: &mut TestAppContext,
) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    let size = protocol::terminal::TerminalSize { cols: 80, rows: 8 };
    let terminal = world.terminal(&workspace, size, b"$ ");
    let (held, asked) = (world.held_list.clone(), world.asked.clone());
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    let tab = SharedString::from(format!("terminal-{terminal}"));
    ui.wait("the terminal's tab", |ui| ui.has(tab.clone()));
    // Its close button shows only while the pointer is over the tab.
    let close = |ui: &mut Ui<'_>| {
        ui.hover(tab.clone());
        ui.click(SharedString::from(format!("close-terminal-{terminal}")));
    };

    a_click_says_it_couldnt_and_can_be_pressed_again(
        &mut ui,
        &asked,
        &held,
        close,
        ("terminal_close", "Couldn't close the terminal"),
    );
}
