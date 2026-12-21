#![cfg(test)]

use std::task::{Context, Waker};

use desktop::app::Quitting;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use protocol::model::SessionStatus;
use test_hub::{Asked, HeldList, TestHub};

use crate::menus::{QUIT, choose};
use crate::support::{Ui, one_chat, open_on_the_chat};

fn last_draft_text(asked: &Asked) -> Option<String> {
    asked.last("session_draft")?.get("draft")?.get("text")?.as_str().map(str::to_string)
}

fn last_prompt_text(asked: &Asked) -> Option<String> {
    asked.last("session_submit")?.get("text")?.as_str().map(str::to_string)
}

fn quit_with_a_held_reply(ui: &mut Ui<'_>, held: &HeldList) {
    ui.allow_quit_to_finish();
    ui.wait("a held hub reply", |_| held.held() > 0);
    quit_from_the_menu(ui);
    ui.wait_for_quit_to_start();
    assert!(ui.view().hub().commands().finished().try_recv().is_err());
    held.let_go();
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
}

#[gpui_kit::test]
fn a_prompt_sent_just_before_quitting_reaches_the_hub(cx: &mut TestAppContext) {
    let (test_hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = test_hub.asked();
    let mut ui = open_on_the_chat(cx, &test_hub, &chat);
    let hub = ui.view().hub().clone();
    ui.paste_text("say:hi");

    // Straight after, with nothing let run in between.
    ui.cx.update_window(ui.handle, |_, window, cx| window.press("enter", cx)).unwrap();
    ui.cx.update(gpui_kit::App::shutdown);

    // The app's threads end once it has quit, so nothing it started may still be under way.
    assert!(hub.commands().finished().try_recv().is_ok(), "quitting didn't wait for the prompt");
    assert_eq!(last_prompt_text(&asked).as_deref(), Some("say:hi"));
}

#[gpui_kit::test]
fn whats_typed_just_before_quitting_is_kept(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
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

fn quit_from_the_menu(ui: &mut Ui<'_>) {
    choose(ui, QUIT.0, QUIT.1);
}

fn open_with_a_repo(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, HeldList) {
    let hub = TestHub::new();
    hub.project("signals");
    let held = hub.wire().held_replies.clone();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    (hub, ui, held)
}

#[gpui_kit::test]
fn quitting_asks_first_when_something_would_be_lost(cx: &mut TestAppContext) {
    let (_hub, mut ui, held) = open_with_a_repo(cx);
    let close = |ui: &mut Ui<'_>| VisualTestContext::from_window(ui.handle, ui.cx).simulate_close();
    assert!(close(&mut ui), "with nothing to lose, it closes");
    assert!(ui.asked().is_none(), "with nothing to lose, it doesn't ask");
    ui.leave_unsent_draft(&held);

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

#[gpui_kit::test]
fn quitting_waits_for_whats_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.input("half a thought");
    ui.view().drafts().flushed().recv().unwrap();
    // One letter, as typing several can take longer than the pause in a test.
    ui.input("?");

    quit_from_the_menu(&mut ui);

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
    assert_eq!(last_draft_text(&asked).as_deref(), Some("half a thought?"));
}

#[gpui_kit::test]
fn quitting_asks_about_whats_typed_once_the_hub_has_had_long_enough_to_take_it(
    composer: &mut TestAppContext,
    answer: &mut TestAppContext,
) {
    for (cx, in_card) in [(composer, false), (answer, true)] {
        let (hub, chat) = one_chat(SessionStatus::Idle, vec![crate::chat_questions::ask("branch")]);
        let held = hub.wire().held_replies.clone();
        let mut ui = open_on_the_chat(cx, &hub, &chat);
        ui.wait("the open card", |ui| ui.visible("write"));
        if in_card {
            ui.click("write");
        }
        ui.input("half");
        ui.view().drafts().flushed().recv().unwrap();
        ui.expire_quit_immediately();
        ui.wait_for_the_sidebar_of_changes();
        held.hold();
        ui.input(" a thought");

        quit_from_the_menu(&mut ui);

        ui.wait("a quit decision", |ui| ui.asked().is_some() || ui.view().quitting == Quitting::Quit);
        let (_, detail) = ui.asked().expect("quitting would lose the draft");
        assert_eq!(detail, "Something in 1 chat hasn't been sent, and quitting loses it.");
    }
}

#[gpui_kit::test]
fn quitting_waits_for_a_prompt_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let asked = hub.asked();
    let held = hub.wire().held_replies.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.wait_for_the_sidebar_of_changes();
    held.hold();
    ui.paste_text("say:look");
    ui.press("enter");

    quit_with_a_held_reply(&mut ui, &held);

    assert_eq!(last_prompt_text(&asked).as_deref(), Some("say:look"));
}

/// A zero-capacity channel lets the save finish only when Quit is actually receiving it.
fn hold_a_save(ui: &mut Ui<'_>) -> flume::Sender<()> {
    ui.allow_quit_to_finish();
    let (saving, saved) = flume::bounded(0);
    ui.cx.update(|cx| desktop::quitting_waits_for(move |_| Some(saved.clone()), cx));
    saving
}

/// What the app keeps on this computer, such as which workspace was open and where the window is, so a change made just
/// before quitting isn't lost. From the menu, and by closing the window, which goes at once with nothing to lose, and
/// the app quits once it's saved.
#[gpui_kit::test]
fn quitting_waits_for_what_the_app_saves_on_this_device(
    from_the_menu: &mut TestAppContext,
    closing: &mut TestAppContext,
) {
    let (_hub, mut ui, _) = open_with_a_repo(from_the_menu);
    let saving = hold_a_save(&mut ui);

    quit_from_the_menu(&mut ui);

    ui.wait("Quit to receive the save", |ui| {
        assert_eq!(ui.view().quitting, Quitting::Waiting);
        saving.try_send(()).is_ok()
    });
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);

    let (_hub, mut ui, _) = open_with_a_repo(closing);
    let saving = hold_a_save(&mut ui);

    ui.close_window_to_quit();
    crate::support::wait_until("window close to receive the save", || {
        ui.cx.run_until_parked();
        assert_eq!(ui.quits(), 0);
        saving.try_send(()).is_ok()
    });
    ui.wait_for_window_quit();
}

#[gpui_kit::test]
fn quitting_waits_for_a_call_on_its_way_to_the_hub(cx: &mut TestAppContext) {
    let (_hub, mut ui, held) = open_with_a_repo(cx);
    held.hold();
    let _reply = ui.view().hub().ask(protocol::client::admin::HubStatus);

    quit_with_a_held_reply(&mut ui, &held);
}

#[gpui_kit::test]
fn quitting_asks_about_a_prompt_the_hub_hasnt_taken_in_time(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let held = hub.wire().held_replies.clone();
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.expire_quit_immediately();
    ui.wait_for_the_sidebar_of_changes();
    held.hold();
    ui.paste_text("say:look");
    ui.press("enter");

    quit_from_the_menu(&mut ui);

    ui.wait("the question", |ui| ui.asked().is_some());
    let (_, detail) = ui.asked().unwrap();
    assert_eq!(detail, "Something in 1 chat hasn't been sent, and quitting loses it.");
}

fn track_gated_task(ui: &mut Ui<'_>) -> (tokio::sync::oneshot::Sender<()>, tokio::sync::oneshot::Receiver<()>) {
    let tasks = ui.cx.read(desktop::app_tasks).unwrap();
    let (release, gate) = tokio::sync::oneshot::channel();
    let finished = tasks.submit(async move { gate.await.unwrap() });
    (release, finished)
}

#[gpui_kit::test]
fn quitting_waits_for_tracked_app_tasks_and_finishes_early(cx: &mut TestAppContext) {
    let (_hub, mut ui, _) = open_with_a_repo(cx);
    ui.allow_quit_to_finish();
    let (release, mut finished) = track_gated_task(&mut ui);

    quit_from_the_menu(&mut ui);
    ui.wait_for_quit_to_start();
    release.send(()).unwrap();

    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(finished.try_recv(), Ok(()));
    assert!(ui.asked().is_none());
}

#[gpui_kit::test]
fn interruptible_quit_timeout_and_cancel_keep_tasks_and_reset_the_deadline(cx: &mut TestAppContext) {
    let (_hub, mut ui, held) = open_with_a_repo(cx);
    ui.leave_unsent_draft(&held);
    let (release, mut finished) = track_gated_task(&mut ui);

    quit_from_the_menu(&mut ui);
    ui.wait("the question", |ui| ui.asked().is_some());
    let expired = ui.cx.read(desktop::shutdown_deadline).expect("active deadline while asking");
    assert_eq!(finished.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty));
    assert!(!release.is_closed(), "timing out an interruptible quit aborted the tracked task");
    let tasks = ui.cx.read(desktop::app_tasks).unwrap();
    let quick = tasks.submit(async { 7usize });
    assert_eq!(quick.blocking_recv(), Ok(7));

    ui.press("enter");
    assert!(ui.asked().is_none());
    assert_eq!(ui.view().quitting, Quitting::No);
    assert_eq!(ui.cx.read(desktop::shutdown_deadline), None, "cancelling quit kept a stale shutdown deadline");
    release.send(()).unwrap();
    assert_eq!(finished.blocking_recv(), Ok(()));
    held.let_go();
    let flushed = ui.view().hub().drafts().flushed();
    ui.wait("the draft to finish flushing", |_| flushed.try_recv().is_ok());

    ui.allow_quit_to_finish();
    let (next_release, mut next_finished) = track_gated_task(&mut ui);
    quit_from_the_menu(&mut ui);
    let next = ui.cx.read(desktop::shutdown_deadline).expect("fresh deadline for the next quit");
    assert!(next > expired, "the next quit reused an expired deadline");
    ui.wait_for_quit_to_start();
    next_release.send(()).unwrap();
    ui.wait("quitting after the fresh budget", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(next_finished.try_recv(), Ok(()));
}

#[gpui_kit::test]
fn expired_deadline_stops_saving_on_app_quit_from_waiting_again(cx: &mut TestAppContext) {
    let (_hub, mut ui, held) = open_with_a_repo(cx);
    ui.leave_unsent_draft(&held);
    quit_from_the_menu(&mut ui);
    ui.wait("the question", |ui| ui.asked().is_some());
    let expired = ui.cx.read(desktop::shutdown_deadline).expect("deadline kept while asking");
    ui.click("quit-act");
    assert_eq!(ui.cx.read(desktop::shutdown_deadline), Some(expired), "continuing quit cleared the deadline");

    let _pending = hold_a_save(&mut ui);
    let mut saving = std::pin::pin!(ui.cx.update(desktop::native_save));
    assert!(saving.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
}

#[gpui_kit::test]
fn native_shutdown_waits_for_a_tracked_app_task(cx: &mut TestAppContext) {
    let (hub, chat) = one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.allow_quit_to_finish();
    let (release, mut finished) = track_gated_task(&mut ui);

    let wait = ui.start_native_quit();
    release.send(()).unwrap();
    ui.cx.foreground_executor().block_test(wait);

    assert_eq!(finished.try_recv(), Ok(()));
}
