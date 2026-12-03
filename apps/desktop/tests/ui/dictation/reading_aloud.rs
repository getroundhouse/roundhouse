//! A finished turn's Read aloud, with a voice that says nothing.

use desktop::reading_aloud::{READ_ALOUD_CARD, READ_ALOUD_NOT_NOW, READ_ALOUD_TURN_ON};
use gpui_kit::{SharedString, TestAppContext};
use protocol::model::SessionStatus;

use client_core::conversation::Readiness;
use client_core::fake_hub::events::{first_turn, replied, text, user_prompt};

use super::support::ready;
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

/// A chat whose one turn ended on a final message, and the button that reads it. Speech asks first, as it does until
/// it's chosen.
fn a_finished_turn(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, SharedString) {
    let events =
        first_turn(user_prompt("Fix the flaky test"), [text("msg-1", "All done."), replied("All done.", 4, 0.01)]);
    let button = SharedString::from(format!("read-aloud/event/{}/0", events.len()));
    let (world, chat) = one_chat(SessionStatus::Idle, events);
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    ready(&mut ui);
    ui.cx.update(desktop::conversing::use_a_silent_voice);
    ui.wait("the turn's Read aloud", |ui| ui.visible(button.clone()));
    (fake, ui, button)
}

fn reading(ui: &mut Ui, button: &SharedString) -> bool {
    ui.shows_label(button, "Stop reading")
}

#[gpui_kit::test]
fn read_aloud_reads_the_final_message_and_pressing_it_again_stops(cx: &mut TestAppContext) {
    let (_fake, mut ui, button) = a_finished_turn(cx);
    ui.cx.update(|cx| desktop::conversing::set_speech_on(true, cx));
    ui.wait("speech to be ready", |ui| ui.cx.update(|cx| desktop::conversing::speech(cx)) == Readiness::Ready);
    assert!(ui.shows_label(&button, "Read aloud"));

    ui.click(button.clone());
    ui.wait("it to read", |ui| reading(ui, &button));
    assert!(!ui.has(READ_ALOUD_CARD), "speech is ready, so nothing asks");

    ui.click(button.clone());
    ui.wait("it to stop", |ui| ui.shows_label(&button, "Read aloud"));
}

#[gpui_kit::test]
fn before_speech_is_on_read_aloud_asks_first_and_reads_once_its_turned_on(cx: &mut TestAppContext) {
    let (_fake, mut ui, button) = a_finished_turn(cx);

    ui.click(button.clone());
    ui.wait("the card to ask", |ui| ui.visible(READ_ALOUD_CARD));
    ui.click(READ_ALOUD_NOT_NOW);
    ui.wait("the card to close", |ui| !ui.has(READ_ALOUD_CARD));
    assert!(!reading(&mut ui, &button), "nothing is read");

    ui.click(button.clone());
    ui.wait("the card to ask again", |ui| ui.visible(READ_ALOUD_CARD));
    ui.click(READ_ALOUD_TURN_ON);
    ui.wait("it to read once the voice is ready", |ui| reading(ui, &button));
    assert!(!ui.has(READ_ALOUD_CARD), "the card goes as it starts");
}

#[gpui_kit::test]
fn with_speech_off_a_turn_has_no_read_aloud(cx: &mut TestAppContext) {
    let (_fake, mut ui, button) = a_finished_turn(cx);
    ui.cx.update(|cx| desktop::conversing::set_speech_on(false, cx));
    ui.wait("the button to go", |ui| !ui.has(button.clone()));
}
