#![cfg(test)]

use std::sync::Arc;

use dictation::empty_model::{self, MODEL};
use dictation::fake::FakeEngine;
use dictation::{Readiness, Setup};
use gpui_kit::{BackGesturePhase, Edges, TestAppContext, px};
use protocol::model::Workspace;
use test_hub::TestHub;

use crate::support::{Phone, a_workspace, id};

const SCRIPT: &[&str] = &["fix", "the", "flaky", "test", "in", "hub"];

/// Gives `phone` dictation's model, which hears as `engine` does, in the directory this returns.
fn with_the_model(phone: &Phone<'_>, engine: &FakeEngine) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let models = dir.path().join("models");
    empty_model::put(&models, MODEL.files).unwrap();
    let engine = engine.clone();
    let load: dictation::Load = Arc::new(move |_| Ok(Box::new(engine.clone()) as Box<dyn dictation::Engine>));
    let runs_here = dictation::RunsHere::Known(Ok(()));
    let setup = Setup { files: MODEL, dir: models, from: String::new(), load, runs_here };
    phone.cx.update(|cx| mobile::use_model(setup, Arc::new(mobile::Told::on_wifi()), cx));
    dir
}

/// A hub with a workspace, and the phone on it with dictation's model.
fn on_a_hub<'a>(
    cx: &'a mut TestAppContext,
    hub: &TestHub,
    engine: &FakeEngine,
) -> (Workspace, Phone<'a>, tempfile::TempDir) {
    let workspace = a_workspace(hub);
    let phone = Phone::open_on(cx, hub);
    let dir = with_the_model(&phone, engine);
    (workspace, phone, dir)
}

fn ready(phone: &Phone<'_>) -> bool {
    phone.cx.update(|cx| matches!(mobile::readiness(cx), Readiness::Ready))
}

fn say(phone: &Phone<'_>, engine: &FakeEngine, said: &str) {
    let audio = engine.saying(said);
    phone.cx.update(|cx| dictation_ui::hear(&audio, cx));
}

#[gpui_kit::test]
fn the_microphone_offers_dictation_then_dictates_a_prompt_that_send_sends_once_its_in(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::scripted(), FakeEngine::new(SCRIPT));
    let (workspace, mut phone, _dir) = on_a_hub(cx, &hub, &engine);
    phone.open_chat(&workspace);

    phone.tap(id(mobile::MICROPHONE));
    phone.wait("the offer", |phone| phone.has(id(mobile::TURN_ON)));
    phone.tap(id(mobile::TURN_ON));
    phone.wait("dictation to be ready", |phone| ready(phone));
    assert!(!phone.has("dictation-sheet"), "turning it on puts the sheet away");

    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));
    assert!(phone.has(id(dictation_ui::CANCEL)), "Cancel beside Finish");
    assert!(!phone.has(id(mobile::MICROPHONE)), "in the microphone's row");
    say(&phone, &engine, "fix the flaky test");
    phone.wait("what's heard", |phone| phone.has(id(dictation_ui::LIVE_LINE)) || !phone.typed().is_empty());

    phone.tap("send");
    phone.wait("the prompt", |phone| !phone.prompts().is_empty());
    assert_eq!(phone.prompts(), ["Fix the flaky test."]);
    assert!(phone.has(id(mobile::MICROPHONE)), "the microphone is back");
    assert!(phone.typed().is_empty());
}

#[gpui_kit::test]
fn hide_the_microphone_turns_dictation_off(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (workspace, mut phone, _dir) = on_a_hub(cx, &hub, &FakeEngine::new(SCRIPT));
    phone.cx.update(|cx| mobile::the_safe_area_is(Edges { left: px(52.0), ..Edges::default() }, cx));
    phone.open_chat(&workspace);

    phone.tap(id(mobile::MICROPHONE));
    phone.wait("the offer", |phone| phone.has(id(mobile::HIDE)));
    assert!(!phone.swipe_back(BackGesturePhase::Committed), "a swipe beside the sheet leaves the chat in place");
    phone.tap(id(mobile::HIDE));

    assert!(!phone.has(id(mobile::MICROPHONE)));
    assert!(!phone.has("dictation-sheet"));
}

#[gpui_kit::test]
fn cancel_keeps_nothing_of_what_was_said(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (workspace, mut phone, _dir) = on_a_hub(cx, &hub, &engine);
    phone.open_chat(&workspace);
    phone.tap(id(mobile::MICROPHONE));
    phone.tap(id(mobile::TURN_ON));
    phone.wait("dictation to be ready", |phone| ready(phone));

    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));
    say(&phone, &engine, "fix the flaky test");
    phone.tap(id(dictation_ui::CANCEL));

    phone.wait("the microphone", |phone| phone.has(id(mobile::MICROPHONE)));
    assert!(phone.typed().is_empty());
    assert!(phone.prompts().is_empty());
}

fn ready_in_a_chat<'a>(
    cx: &'a mut TestAppContext,
    hub: &TestHub,
    engine: &FakeEngine,
) -> (Phone<'a>, tempfile::TempDir) {
    let (workspace, mut phone, dir) = on_a_hub(cx, hub, engine);
    phone.open_chat(&workspace);
    phone.tap(id(mobile::MICROPHONE));
    phone.tap(id(mobile::TURN_ON));
    phone.wait("dictation to be ready", |phone| ready(phone));
    (phone, dir)
}

#[gpui_kit::test]
fn leaving_the_app_puts_in_what_was_said_before_the_model_is_let_go_of_and_sends_nothing(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (mut phone, _dir) = ready_in_a_chat(cx, &hub, &engine);
    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));
    say(&phone, &engine, "fix the flaky test");

    phone.take_off_screen();

    phone.wait("what was said", |phone| phone.typed() == "Fix the flaky test.");
    phone.wait("the model to be let go of", |phone| {
        phone.cx.update(|cx| matches!(mobile::readiness(cx), Readiness::Off))
    });
    assert!(phone.prompts().is_empty());
}

#[gpui_kit::test]
fn another_chat_in_the_composers_place_ends_the_recording(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (mut phone, _dir) = ready_in_a_chat(cx, &hub, &engine);
    let first = phone.chat_shown().unwrap();
    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));

    phone.tap("chats");
    phone.choose("New chat");
    phone.wait("the new chat", |phone| phone.chat_shown().is_some_and(|shown| shown != first));

    assert!(!phone.has(id(dictation_ui::STOP)), "the recording ended");
    say(&phone, &engine, "fix the flaky test");
    phone.frame();
    assert!(phone.typed().is_empty(), "nothing reaches the new chat's composer");
}

#[gpui_kit::test]
fn finishing_with_nothing_said_says_so_until_it_dictates_again(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (mut phone, _dir) = ready_in_a_chat(cx, &hub, &engine);
    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));

    phone.tap(id(dictation_ui::STOP));
    phone
        .wait("it to say nothing was heard", |phone| phone.chat_says().as_deref() == Some(dictation_ui::NOTHING_HEARD));

    phone.tap(id(mobile::MICROPHONE));
    phone.wait("it to dictate", |phone| phone.has(id(dictation_ui::STOP)));
    assert_eq!(phone.chat_says(), None);
}

fn microphones(phone: &Phone<'_>, headset: Option<&str>) {
    phone.cx.update(|cx| crate::support::microphones(headset, cx));
}

#[gpui_kit::test]
fn settings_and_a_long_press_share_the_choice_and_only_list_inputs_on_demand(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (workspace, mut phone, _dir) = on_a_hub(cx, &hub, &engine);
    microphones(&phone, Some("original"));
    phone.tap("settings");
    phone.tap(mobile::DICTATION);
    phone.choose("On");
    phone.wait("dictation ready", |phone| ready(phone));
    assert!(phone.has(mobile::INPUT));
    phone.tap(mobile::PAUSE_MEDIA);
    assert_eq!(phone.cx.update(|cx| mobile::microphone_lists(cx)), 0);
    phone.tap(mobile::INPUT);
    phone.wait("the AirPods", |phone| phone.has_control("AirPods Pro"));
    phone.choose("AirPods Pro");
    phone.tap("back");
    phone.open_chat(&workspace);
    phone.type_into("composer", "Keep this draft.");
    assert_eq!(phone.cx.update(|cx| mobile::microphone_lists(cx)), 1);

    microphones(&phone, Some("different"));
    phone.press_long(mobile::MICROPHONE);
    phone.wait("the saved pair marked disconnected", |phone| phone.has_control("AirPods Pro (disconnected)"));
    assert!(!phone.has(dictation_ui::STOP));
    assert_eq!(phone.cx.update(|cx| mobile::microphone_lists(cx)), 2);
    phone.choose("System default");
    microphones(&phone, None);
    phone.tap(mobile::MICROPHONE);
    phone.wait("the default starts without another picker", |phone| phone.has(dictation_ui::STOP));
    assert_eq!(
        phone.cx.update(|cx| dictation_ui::inputs::last_recording(cx)),
        Some(sound::MicrophoneOptions { choice: None, pause_media: true })
    );
    phone.tap(dictation_ui::CANCEL);
    assert_eq!(phone.typed(), "Keep this draft.");
    assert_eq!(phone.cx.update(|cx| mobile::microphone_lists(cx)), 2);
}

#[gpui_kit::test]
fn a_missing_microphone_asks_for_a_replacement_and_cancel_keeps_the_choice_and_draft(cx: &mut TestAppContext) {
    let (hub, engine) = (TestHub::new(), FakeEngine::new(SCRIPT));
    let (mut phone, _dir) = ready_in_a_chat(cx, &hub, &engine);
    phone.type_into("composer", "A draft");
    microphones(&phone, Some("original"));
    phone.press_long(mobile::MICROPHONE);
    phone.wait("the input menu", |phone| phone.has_control("AirPods Pro"));
    phone.choose("AirPods Pro");
    microphones(&phone, Some("different"));
    phone.tap(mobile::MICROPHONE);
    phone.wait("a replacement", |phone| phone.has("replace-default"));
    assert!(!phone.has(dictation_ui::STOP));
    phone.tap("action-sheet-cancel");
    assert!(!phone.has("action-sheet"));
    assert_eq!(phone.typed(), "A draft");

    microphones(&phone, None);
    phone.tap(mobile::MICROPHONE);
    phone.wait("the choice was kept", |phone| phone.has(("replace-input", 0_usize)));
    phone.tap(("replace-input", 0_usize));
    assert!(!phone.has("action-sheet"));
    assert!(!phone.has(dictation_ui::STOP));
    assert_eq!(phone.typed(), "A draft");
    phone.tap(mobile::MICROPHONE);
    phone.wait("recording with the replacement", |phone| phone.has(dictation_ui::STOP));
    let options = phone.cx.update(|cx| dictation_ui::inputs::last_recording(cx)).unwrap();
    assert_eq!(options.choice.unwrap().id, "built-in");
    assert!(!options.pause_media);
    say(&phone, &engine, "fix the flaky test");
    phone.wait("speech from the replacement", |phone| phone.has(dictation_ui::LIVE_LINE) || phone.typed() != "A draft");
    phone.tap(dictation_ui::CANCEL);
    assert_eq!(phone.typed(), "A draft");
}
