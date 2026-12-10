use desktop::workspace_pane::{
    CONVERSATION_BAR, CONVERSATION_CARD, CONVERSATION_MODE, CONVERSATION_NOT_NOW, CONVERSATION_STOP,
    CONVERSATION_TURN_ON, CONVERSATION_TYPE, LIVE_LINE, SPACE_TALKS_AFTER,
};
use dictation::fake::FakeEngine;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::event::EventBody;
use protocol::model::{ClientDevice, Interaction, SessionStatus};
use test_hub::events::{first_turn, replied, text, user_prompt};
use test_hub::{Asked, World};

use super::holding_space::hold_for;
use super::support::{
    SCRIPT, dictating, ended, hearing, let_go, on_the_keyboard, press_space, ready, say, type_keys, use_model,
};
use crate::support::made_up_model::{made_up, put};
use crate::support::{FakeHub, Ui, one_chat, open_on_the_chat};

pub(super) fn in_conversation_mode(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, FakeEngine, Asked) {
    in_conversation_mode_with(cx, &[], Vec::new())
}

fn in_conversation_mode_with<'a>(
    cx: &'a mut TestAppContext,
    typed: &[&'static str],
    events: Vec<EventBody>,
) -> (FakeHub, Ui<'a>, FakeEngine, Asked) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, events);
    world.accept_submissions = true;
    let asked = world.asked.clone();
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    let engine = ready(&mut ui);
    for key in typed {
        type_keys(&mut ui, key, key);
    }
    ui.cx.update(|cx| {
        desktop::conversing::use_a_silent_voice(cx);
        desktop::conversing::set_speech_on(true, cx);
    });
    ui.click(CONVERSATION_MODE);
    ui.wait("the bar to take the composer's place", |ui| ui.has(CONVERSATION_BAR));
    (fake, ui, engine, asked)
}

fn on(ui: &mut Ui) -> bool {
    let pane = ui.pane().unwrap();
    let session = ui.cx.read_entity(&pane, |pane, _| pane.session().cloned()).unwrap();
    !matches!(session.interaction, Interaction::Typing)
}

#[gpui_kit::test]
fn the_button_turns_conversation_mode_on_and_typing_turns_it_off_with_what_was_typed(cx: &mut TestAppContext) {
    let (_fake, mut ui, _, _) = in_conversation_mode(cx);
    assert!(on(&mut ui), "the hub's record says so");

    type_keys(&mut ui, "a", "a");
    type_keys(&mut ui, "b", "b");
    ui.wait("the composer to come back", |ui| !ui.has(CONVERSATION_BAR) && !on(ui));
    assert_eq!(ui.composer_text(), "ab", "with what was typed in it");
    assert_eq!(ui.view().error, None, "a key that asks again before the hub has turned it off isn't refused");
}

/// Space types nothing in the bar, so holding it talks sooner than where it types.
#[gpui_kit::test]
fn space_held_briefly_talks_and_a_brush_of_it_does_not(cx: &mut TestAppContext) {
    let (_fake, mut ui, _engine, _) = in_conversation_mode(cx);

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER / 2);
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    assert!(!dictating(&mut ui), "a brush of the key");

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    assert!(dictating(&mut ui), "held as long as it takes to listen");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
}

pub(super) fn spoken(asked: &Asked) -> Option<String> {
    let prompt = asked.last("session_send")?;
    prompt.get("spoken")?.as_bool()?.then(|| prompt.get("text")?.as_str().map(str::to_string))?
}

#[gpui_kit::test]
fn letting_go_of_space_sends_what_was_said_out_loud(cx: &mut TestAppContext) {
    let (_fake, mut ui, engine, asked) = in_conversation_mode(cx);

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ended(&mut ui);

    ui.wait("what was said to be sent out loud", |_| spoken(&asked).is_some());
    assert!(ui.has(CONVERSATION_BAR), "the mode stays on");
    assert_eq!(ui.composer_text(), "", "nothing is left typed");
}

#[gpui_kit::test]
fn something_long_said_stays_in_the_bar(cx: &mut TestAppContext) {
    let (_fake, mut ui, engine, _) = in_conversation_mode(cx);

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    // Sentences and pauses end what's heard so far.
    let said = format!("{}fix the flaky test", "fix the flaky test in the hub. / ".repeat(4));
    say(&mut ui, &engine, &said);
    ui.wait_saying(
        "four finished sentences in the composer",
        |ui| ui.composer_text().matches("hub.").count() == 4,
        |ui| format!("composer contained {:?}", ui.composer_text()),
    );
    hearing(&mut ui, "fix the");
    let composer = ui.composer_text();
    assert_eq!(composer.matches("hub.").count(), 4, "{composer:?}");

    // The words still being heard come last, so they're what anything too long pushes out.
    let (bar, esc, still) = (ui.bounds(CONVERSATION_BAR), ui.bounds(CONVERSATION_STOP), ui.bounds(LIVE_LINE));
    assert!(still.left() >= bar.left() && still.right() <= esc.left(), "{still:?} in {bar:?}, before {esc:?}");
    assert!(still.size.height < bar.size.height, "one line: {still:?} in {bar:?}");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
}

#[gpui_kit::test]
fn what_was_typed_before_is_not_said(cx: &mut TestAppContext) {
    let (_fake, mut ui, engine, asked) = in_conversation_mode_with(cx, &["n", "o", "t", "e"], Vec::new());

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ended(&mut ui);

    ui.wait("what was said to be sent out loud", |_| spoken(&asked).is_some());
    assert_eq!(spoken(&asked).as_deref(), Some("Fix the flaky test."), "only what was said");
    assert_eq!(ui.composer_text(), "note", "what was typed is kept");
}

/// Dictation's model is all here, so turning it on has it ready at once, and speech's voice reads nothing.
fn neither_on(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, FakeEngine) {
    let (mut world, chat) = one_chat(SessionStatus::Idle, Vec::new());
    world.accept_submissions = true;
    let (fake, mut ui) = open_on_the_chat(cx, world, &chat);
    let (files, bodies) = made_up(&["coreml/vocab.json"], 100);
    let models = fake.source().paths.data_dir.join("models");
    put(&models, &files, &files.files[0], &bodies[0]);
    let engine = FakeEngine::new(SCRIPT);
    let loads = engine.clone();
    use_model(&mut ui, &models, files, "", move |_| Ok(loads.clone()));
    ui.cx.update(desktop::conversing::use_a_silent_voice);
    (fake, ui, engine)
}

#[gpui_kit::test]
fn the_mode_starts_once_the_card_has_dictation_and_speech_turned_on(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = neither_on(cx);

    ui.click(CONVERSATION_MODE);
    ui.wait("the card to open", |ui| ui.has(CONVERSATION_CARD));
    assert!(!on(&mut ui), "the mode isn't asked for before it can work");
    assert_eq!(ui.label(CONVERSATION_TURN_ON).as_deref(), Some("Turn on both"));

    ui.click(CONVERSATION_TURN_ON);
    ui.wait("the mode to start by itself", |ui| ui.has(CONVERSATION_BAR) && on(ui));
    assert!(!ui.has(CONVERSATION_CARD), "the card is done with");
}

#[gpui_kit::test]
fn not_now_closes_the_card_and_nothing_starts(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = neither_on(cx);

    ui.click(CONVERSATION_MODE);
    ui.wait("the card to open", |ui| ui.has(CONVERSATION_CARD));
    ui.click(CONVERSATION_NOT_NOW);
    ui.wait("the card to close", |ui| !ui.has(CONVERSATION_CARD));

    ui.cx.update(|cx| {
        desktop::dictating::set_on(true, cx);
        desktop::conversing::set_speech_on(true, cx);
    });
    ui.wait("dictation and speech to be ready", |ui| ui.cx.update(|cx| desktop::conversing::is_ready(cx)));
    ui.frame();
    assert!(!on(&mut ui) && !ui.has(CONVERSATION_BAR), "the mode stays off");
}

/// The mode is on before dictation is ready here, as when the conversation came from another device first.
#[gpui_kit::test]
fn holding_space_does_nothing_until_dictation_is_ready(cx: &mut TestAppContext) {
    let (_fake, mut ui, engine, asked) = in_conversation_mode(cx);
    ui.cx.update(|cx| desktop::dictating::set_on(false, cx));
    ui.wait("the bar to say what's missing", |ui| ui.has(CONVERSATION_TURN_ON));

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    assert!(!dictating(&mut ui), "nothing is heard");
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ui.frame();

    assert!(spoken(&asked).is_none(), "nothing is said");
    assert_eq!(ui.composer_text(), "", "no space is typed");
    assert!(ui.has(CONVERSATION_BAR), "the mode stays on");
}

#[gpui_kit::test]
fn holding_space_sends_nothing_until_speech_is_ready_too(cx: &mut TestAppContext) {
    let (_fake, mut ui, engine, asked) = in_conversation_mode(cx);
    ui.cx.update(|cx| desktop::conversing::set_speech_on(false, cx));
    ui.wait("the bar to say what's missing", |ui| ui.has(CONVERSATION_TURN_ON));

    on_the_keyboard(&mut ui, true);
    press_space(&mut ui);
    hold_for(&mut ui, SPACE_TALKS_AFTER);
    assert!(!dictating(&mut ui), "nothing is heard");
    say(&mut ui, &engine, "fix the flaky test");
    on_the_keyboard(&mut ui, false);
    let_go(&mut ui);
    ui.frame();

    assert!(spoken(&asked).is_none(), "nothing is said");
    assert!(ui.has(CONVERSATION_BAR), "the mode stays on");
}

#[gpui_kit::test]
fn the_key_does_nothing_where_the_card_cant_show(cx: &mut TestAppContext) {
    let (_fake, mut ui, _) = neither_on(cx);
    ui.cx.update(|cx| desktop::dictating::set_on(false, cx));
    ui.wait("the mode's button to go", |ui| !ui.has(CONVERSATION_MODE));

    ui.cx.update(|cx| cx.dispatch_action(&desktop::ConversationMode));
    ui.frame();
    assert!(!ui.has(CONVERSATION_CARD), "no card");

    ui.cx.update(|cx| {
        desktop::dictating::set_on(true, cx);
        desktop::conversing::set_speech_on(true, cx);
    });
    ui.wait("dictation and speech to be ready", |ui| ui.cx.update(|cx| desktop::conversing::is_ready(cx)));
    ui.frame();
    assert!(!on(&mut ui) && !ui.has(CONVERSATION_BAR), "the mode stays off");
}

/// The fake hub refuses every change.
#[gpui_kit::test]
fn the_hub_refusing_to_turn_the_mode_off_says_why_and_it_can_be_asked_again(cx: &mut TestAppContext) {
    let this_mac = ClientDevice { id: "this-mac".into(), name: "This Mac".into() };
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    let started = EventBody::ConversationStarted { device: this_mac.clone() };
    let chat = world.chat(&workspace, SessionStatus::Idle, vec![started]);
    let session = world.sessions.iter_mut().find(|session| session.id == chat).unwrap();
    session.interaction = Interaction::Conversation { device: Box::new(this_mac.clone()) };
    let fake = FakeHub::holding(world);
    fake.wire().refuse(
        |req| matches!(req, protocol::client::ClientRequest::SessionConversationEnd(_)),
        protocol::client::ApiError::new(protocol::client::ErrorCode::Unsupported, "not supported"),
    );
    std::fs::write(fake.source().paths.data_dir.join("device-id"), this_mac.id.to_string()).unwrap();
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("the bar, since the conversation is on this Mac", |ui| ui.has(CONVERSATION_BAR));
    ui.wait("the conversation to be here", here);

    for asking in ["first", "again"] {
        ui.click(CONVERSATION_TYPE);
        ui.wait(&format!("the refusal, asking {asking}"), |ui| ui.view().error.is_some());
        assert_eq!(
            ui.view().error.as_deref(),
            Some("Couldn't turn conversation mode off: this hub can't do that until it's updated")
        );
        assert!(ui.has(CONVERSATION_BAR), "the mode is still on, asking {asking}");
        ui.wait(&format!("the conversation to carry on, asking {asking}"), here);
        ui.click("dismiss-error");
    }
}

fn here(ui: &mut Ui) -> bool {
    let pane = ui.pane().unwrap();
    ui.cx.read_entity(&pane, desktop::workspace_pane::WorkspacePane::conversation_is_here)
}

/// Its replies are read out already, so a chat whose conversation is here has no Read aloud until the mode ends.
#[gpui_kit::test]
fn a_chat_in_conversation_mode_here_has_no_read_aloud_until_it_ends(cx: &mut TestAppContext) {
    let events = first_turn(user_prompt("Fix the flaky test."), [text("m1", "Done."), replied("m1", 2, 0.01)]);
    let (_fake, mut ui, _, _) = in_conversation_mode_with(cx, &[], events);
    ui.wait("the reply with its Copy", |ui| !ui.shown("copy-reply/").is_empty());
    assert!(ui.shown("read-aloud/").is_empty(), "none while the conversation is here");

    type_keys(&mut ui, "a", "a");
    ui.wait("Read aloud once the mode is off", |ui| !ui.shown("read-aloud/").is_empty());
}
