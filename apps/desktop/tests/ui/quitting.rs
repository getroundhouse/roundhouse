//! Quitting, which waits for what was started on the hub, and for what's typed to be kept, but not for the agent, and
//! asks first about what it would still lose.

#![cfg(test)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use client_core::fake_hub::{Asked, HeldList, World};
use desktop::app::Quitting;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use protocol::model::SessionStatus;

use crate::menus::{QUIT, choose};
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat, open_on_the_world};

fn last_draft_text(asked: &Asked) -> Option<String> {
    asked.last("session_draft")?.get("draft")?.get("text")?.as_str().map(str::to_string)
}

fn last_prompt_text(asked: &Asked) -> Option<String> {
    asked.last("session_prompt")?.get("text")?.as_str().map(str::to_string)
}

/// Lets `held` go after `after`, and sets the returned flag first, so a test can tell that quitting waited for it.
fn release_after(held: &HeldList, after: Duration) -> Arc<AtomicBool> {
    let released = Arc::new(AtomicBool::new(false));
    let (held, flag) = (held.clone(), released.clone());
    std::thread::spawn(move || {
        waiting::thread::for_what_mustnt_happen(after);
        flag.store(true, Ordering::SeqCst);
        held.let_go();
    });
    released
}

#[gpui_kit::test]
fn a_prompt_sent_just_before_quitting_reaches_the_hub(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_prompts = true;
    let asked = world.asked.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    let hub = ui.view().hub().clone();
    ui.input("say:hi");

    // Straight after, with nothing let run in between.
    ui.cx.update_window(ui.handle, |_, window, cx| window.press("enter", cx)).unwrap();
    ui.cx.update(gpui_kit::App::shutdown);

    // The app's threads end once it has quit, so nothing it started may still be under way. The test's carry on.
    assert!(hub.commands().finished().try_recv().is_ok(), "quitting didn't wait for the prompt");
    assert_eq!(last_prompt_text(&asked).as_deref(), Some("say:hi"));
}

#[gpui_kit::test]
fn whats_typed_just_before_quitting_is_kept(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = world.asked.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    // The first change is kept at once, so once the hub has answered it, the one after it waits for typing to pause.
    ui.input("half");
    ui.view().drafts().flushed().recv().unwrap();
    assert_eq!(last_draft_text(&asked).as_deref(), Some("half"));
    ui.input(" a thought");

    // Straight after, with nothing let run in between.
    ui.cx.update(gpui_kit::App::shutdown);

    assert_eq!(
        last_draft_text(&asked).as_deref(),
        Some("half a thought"),
        "quitting didn't wait for what was typed to be kept"
    );
}

/// Leaves something only the app has, which quitting would lose: what's typed in the new-workspace dialog while the
/// hub doesn't answer, so it can't keep it until this goes, and quitting gives up on it soon.
fn leave_something_in_the_dialog(ui: &mut Ui<'_>, held: &HeldList) {
    ui.give_up_on_a_frozen_hub_soon();
    ui.open_new_workspace();
    held.hold();
    ui.input("half a thought");
    ui.press("escape");
}

fn quit_from_the_menu(ui: &mut Ui<'_>) {
    choose(ui, QUIT.0, QUIT.1);
}

fn open_with_a_repo(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, HeldList) {
    let mut world = World::default();
    world.repo("signals");
    let held = world.held_replies.clone();
    let (fake, mut ui) = open_on_the_world(cx, world);
    ui.wait("the repository", |ui| ui.view().records().repos().len() == 1);
    (fake, ui, held)
}

/// Quitting asks once, however often it's asked to quit while it waits or asks, and asks again after being told to keep
/// working, rather than take that as the answer for good. Closing the window quits the app, so it asks as quitting
/// does, and the window stays open while it asks. Each step follows the one before in one window, each waiting for a
/// question only it asks, since the one before was answered.
#[gpui_kit::test]
fn quitting_asks_first_when_something_would_be_lost(cx: &mut TestAppContext) {
    let (_fake, mut ui, held) = open_with_a_repo(cx);
    let close = |ui: &mut Ui<'_>| VisualTestContext::from_window(ui.handle, ui.cx).simulate_close();
    assert!(close(&mut ui), "with nothing to lose, it closes");
    assert!(ui.asked().is_none(), "with nothing to lose, it doesn't ask");
    leave_something_in_the_dialog(&mut ui, &held);

    // Twice before anything runs, so the second comes as the first waits, and again from the menu as it asks.
    ui.cx.update(|cx| {
        cx.dispatch_action(&desktop::Quit);
        cx.dispatch_action(&desktop::Quit);
    });
    ui.wait("the question", |ui| ui.asked().is_some());
    quit_from_the_menu(&mut ui);
    let (title, detail) = ui.asked().unwrap();
    assert_eq!(title, "Quit Roundhouse?");
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and quitting loses it.");
    // Return keeps working, so it loses nothing.
    ui.press("enter");
    assert!(ui.asked().is_none(), "it asked more than once");
    assert_eq!(ui.view().quitting, Quitting::No);

    assert!(!close(&mut ui), "it stays open to ask");

    ui.wait("the question again, rather than the answer taken as given", |ui| ui.asked().is_some());
    ui.click("quit-act");
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
}

/// What's typed and not yet kept, since typing hasn't paused, is on its way to the hub, so quitting waits for it
/// rather than asking.
#[gpui_kit::test]
fn quitting_waits_for_whats_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = world.asked.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.input("half a thought");
    ui.view().drafts().flushed().recv().unwrap();
    // Once the hub has answered a change, the one after it waits for typing to pause. One letter, as typing several
    // can take longer than the pause in a test.
    ui.input("?");

    quit_from_the_menu(&mut ui);

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
    assert_eq!(last_draft_text(&asked).as_deref(), Some("half a thought?"));
}

/// What's typed is lost if the hub hasn't got it by the time the app goes, as when the hub doesn't answer, so quitting
/// waits only so long for it, then asks.
#[gpui_kit::test]
fn quitting_asks_about_whats_typed_once_the_hub_has_had_long_enough_to_take_it(cx: &mut TestAppContext) {
    let (world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let held = world.held_replies.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.input("half");
    ui.view().drafts().flushed().recv().unwrap();
    ui.give_up_on_a_frozen_hub_soon();
    ui.wait_for_the_sidebar_of_changes();
    held.hold();
    ui.input(" a thought");

    quit_from_the_menu(&mut ui);

    ui.wait("the question", |ui| ui.asked().is_some());
    let (_, detail) = ui.asked().unwrap();
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and quitting loses it.");
}

/// A prompt the hub hasn't recorded yet is lost if the app goes first, so quitting waits for it, rather than asking.
#[gpui_kit::test]
fn quitting_waits_for_a_prompt_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_prompts = true;
    let asked = world.asked.clone();
    let held = world.held_replies.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.wait_for_the_sidebar_of_changes();
    held.hold();
    ui.input("say:look");
    ui.press("enter");
    // Well within the wait.
    let released = release_after(&held, Duration::from_millis(500));

    quit_from_the_menu(&mut ui);

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(released.load(Ordering::SeqCst), "it quit before the hub could answer");
    assert!(ui.asked().is_none());
    assert_eq!(last_prompt_text(&asked).as_deref(), Some("say:look"));
}

/// Quitting waits for any call the app has made that the hub hasn't answered yet, as it does for what's typed.
#[gpui_kit::test]
fn quitting_waits_for_a_call_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (_fake, mut ui, held) = open_with_a_repo(cx);
    held.hold();
    let _reply = ui.view().hub().ask(protocol::client::admin::HubStatus);
    let released = release_after(&held, Duration::from_millis(500));

    quit_from_the_menu(&mut ui);

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(released.load(Ordering::SeqCst), "it quit before the hub could answer");
}

#[gpui_kit::test]
fn quitting_asks_about_a_prompt_the_hub_hasnt_taken_in_time(cx: &mut TestAppContext) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_prompts = true;
    let held = world.held_replies.clone();
    let (_fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ui.give_up_on_a_frozen_hub_soon();
    ui.wait_for_the_sidebar_of_changes();
    held.hold();
    ui.input("say:look");
    ui.press("enter");

    quit_from_the_menu(&mut ui);

    ui.wait("the question", |ui| ui.asked().is_some());
    let (_, detail) = ui.asked().unwrap();
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and quitting loses it.");
}
