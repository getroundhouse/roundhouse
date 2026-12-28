use desktop::workspace_pane::{CONVERSATION_BAR, CONVERSATION_STOP, CONVERSATION_TYPE, SPACE_TALKS_AFTER};
use gpui_kit::TestAppContext;
use protocol::client::chat_view::ChatStatus;
use protocol::model::SessionStatus;
use protocol::worker::sessions::{Execution, WorkerEvent};

use super::conversation::{in_conversation_mode, speak, spoken};
use super::holding_space::hold_for;
use super::support::{dictating, ended, hold_option_space, let_go, on_the_keyboard, press_space, say};

#[gpui_kit::test]
fn stop_in_the_conversation_bar_waits_for_the_worker_and_offers_another_try(cx: &mut TestAppContext) {
    let (hub, mut ui, _, _) = in_conversation_mode(cx);
    let chat = ui.active_chat();
    let session = hub.update_session(&chat, |s| s.status = SessionStatus::Running);
    let worker = hub.worker(&session.workspace_id);
    ui.wait("Stop in the bar", |ui| ui.on(CONVERSATION_STOP));
    ui.click(CONVERSATION_STOP);
    ui.wait("Stop to turn off", |ui| ui.off(CONVERSATION_STOP));
    worker.sessions().publish(&chat, WorkerEvent::StopFailed { cause: "still running".into() });
    let retry = "The agent may still be working. Press Stop to try again.";
    ui.wait("another try", |ui| ui.on(CONVERSATION_STOP) && ui.label("composer-warning").as_deref() == Some(retry));
    ui.click(CONVERSATION_STOP);
    ui.wait("the retry", |ui| ui.off(CONVERSATION_STOP) && !ui.has("composer-warning"));
    worker.sessions().publish(&chat, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    worker.sessions().publish(&chat, WorkerEvent::Stopped);
    ui.wait("the bar ready to talk again", |ui| ui.has(CONVERSATION_BAR) && !ui.has(CONVERSATION_STOP));
}

#[gpui_kit::test]
fn stop_pauses_talking_but_i_can_still_dictate_into_the_composer(cx: &mut TestAppContext) {
    let (hub, mut ui, engine, asked) = in_conversation_mode(cx);
    hub.update_session(&ui.active_chat(), |s| s.status = SessionStatus::Running);
    ui.wait("Stop in the bar", |ui| ui.on(CONVERSATION_STOP));
    ui.click(CONVERSATION_STOP);
    ui.wait("Stop to turn off", |ui| ui.off(CONVERSATION_STOP));

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    assert!(!dictating(&mut ui));
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);

    ui.click(CONVERSATION_TYPE);
    ui.wait("the composer while stopping", |ui| ui.off("stop"));
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the flaky test");
    let_go(&mut ui);
    ended(&mut ui);
    assert_eq!(ui.composer_text(), "Fix the flaky test.");
    assert!(spoken(&asked).is_none());
}

#[gpui_kit::test]
fn a_stop_while_talking_keeps_the_words_even_if_it_finishes_before_space_is_released(cx: &mut TestAppContext) {
    let (hub, mut ui, engine, asked) = in_conversation_mode(cx);
    let chat = ui.active_chat();
    let session = hub.update_session(&chat, |s| s.status = SessionStatus::Running);
    ui.wait("the agent to start", |ui| ui.agent_works());
    speak(&mut ui, &engine);
    hub.connect("test").unwrap().session_cancel(&chat).unwrap();
    ui.wait("the other device’s Stop", |ui| {
        ui.chat_view().is_some_and(|view| matches!(view.status, ChatStatus::Stopping(_)))
    });
    let worker = hub.worker(&session.workspace_id);
    worker.sessions().publish(&chat, WorkerEvent::ExecutionChanged(Box::new(Execution::without_an_agent())));
    worker.sessions().publish(&chat, WorkerEvent::Stopped);
    ui.wait_for_stop();
    let_go(&mut ui);
    ui.wait("the bar ready again", |ui| ui.has(CONVERSATION_TYPE));
    ui.wait_for_commands();
    assert!(spoken(&asked).is_none());
    ui.click(CONVERSATION_TYPE);
    ui.wait("the saved words", |ui| !ui.has(CONVERSATION_BAR) && ui.composer_text() == "Fix the flaky test.");
}
