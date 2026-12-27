#![cfg(test)]

use std::task::{Context, Waker};

use desktop::app::Quitting;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext, VisualTestContext};
use protocol::client::ClientRequest;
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
    let prompt = test_hub.wire().hold(|request| matches!(request, ClientRequest::SessionSubmit(_)));
    ui.allow_quit_to_finish();
    let tasks = ui.cx.read(desktop::app_tasks).unwrap();
    ui.paste_text("say:hi");
    assert!(!hub.commands().has_waiter());

    // Straight after, with nothing let run in between.
    ui.cx.update_window(ui.handle, |_, window, cx| window.press("enter", cx)).unwrap();
    let wait = ui.cx.update(desktop::app::native_quit);

    // Drive the callback ourselves so GPUI's shutdown limit can't cut off the held prompt.
    tasks.handle().block_on(async {
        let mut wait = std::pin::pin!(wait);
        tokio::select! {
            biased;
            () = &mut wait => panic!("Quit finished while the prompt was held"),
            () = waiting::task::wait("Quit to start waiting and the prompt to reach the wire", || {
                tasks.wait_started() && prompt.held() == 1
            }) => {}
        }
        assert!(hub.is_sending(&chat));
        assert!(hub.commands().has_waiter(), "Quit didn't wait for the prompt command");
        prompt.let_go();
        waiting::task::for_signal("native Quit", wait).await;
    });

    assert!(hub.commands().finished().try_recv().is_ok(), "quitting didn't wait for the prompt");
    assert_eq!(asked.count("session_submit"), 1);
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
    assert_eq!(asked.command_drains(), 0);
    ui.input(" a thought");

    // Straight after, with nothing let run in between.
    ui.cx.update(gpui_kit::App::shutdown);

    assert_eq!(asked.command_drains(), 1, "native shutdown must run the registered Quit callback");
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
    let mut saving = std::pin::pin!(ui.cx.update(desktop::app::native_quit));
    assert!(saving.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
}

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn closing_the_last_window_warns_before_quitting_with_background_activity_off(cx: &mut TestAppContext) {
    let (_hub, mut ui, held) = open_with_a_repo(cx);
    ui.cx.update(|cx| desktop::set_permission(desktop::Permission::Background, desktop::Standing::Off, cx));
    assert!(!VisualTestContext::from_window(ui.handle, ui.cx).simulate_close());
    ui.wait("the warning", |ui| ui.has("login-items"));
    assert!(!ui.has("quit-stop-hub"));
    ui.press("escape");
    assert_eq!(ui.view().quitting, Quitting::No);
    ui.leave_unsent_draft(&held);
    quit_from_the_menu(&mut ui);
    ui.wait("the combined warning", |ui| ui.has("login-items"));
    let (_, detail) = ui.asked().unwrap();
    assert!(detail.contains("Something in 1 chat") && detail.contains("may stop agents"), "{detail}");
    ui.click("quit-act");
    ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
}
