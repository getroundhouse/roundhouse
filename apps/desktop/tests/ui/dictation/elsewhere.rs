use std::time::Duration;

use desktop::app::Quitting;
use desktop::dictating::ELSEWHERE_STATUS;
use desktop::{Permission, Standing};
use dictation::fake::FakeEngine;
use dictation_ui::RIGHT_COMMAND_DICTATES_AFTER;
use gpui_kit::{AnyWindowHandle, TestAppContext, VisualTestContext};
use kept_recordings::{Field, How, InsertedBy};
use sound::Quieting;
use test_hub::TestHub;

use super::keeping::kept;
use super::support::{dictating, hearing, hold_option_space, open_on_a_chat, open_voice_settings, ready, say};
use crate::support::{Ui, direct_source};

/// Turns on dictating in other apps, with muting while dictating.
fn turn_on(ui: &mut Ui) {
    ui.cx.update(|cx| dictation_ui::focus_another_app(Some("TextEdit"), cx));
    open_voice_settings(ui);
    ui.click_label("Dictate in other apps");
    ui.click_label("Mute sound while dictating");
    ui.press("escape");
    ui.wait("keys in other apps to be heard", |ui| ui.cx.update(dictation_ui::watching_other_apps));
}

fn hold(ui: &mut Ui, down: bool) {
    ui.cx.update(|cx| dictation_ui::hold_right_command(down, cx));
    ui.cx.run_until_parked();
}

fn muted(ui: &mut Ui) -> bool {
    ui.cx.read(|cx| dictation_ui::quiets_while_dictating(Quieting::MuteOutput, cx))
}

fn windows(ui: &mut Ui) -> usize {
    ui.cx.update(|cx| cx.windows().len())
}

fn inserted(ui: &mut Ui) -> Vec<String> {
    ui.cx.update(dictation_ui::inserted_elsewhere)
}

fn dictate(ui: &mut Ui, engine: &FakeEngine, nth: usize) {
    hold(ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    say(ui, engine, "fix the test");
    hold(ui, false);
    ui.wait("what was said to go in", |ui| inserted(ui).len() == nth);
}

/// What the clipboard holds, and how many times what it held has been put back.
fn clipboard(ui: &mut Ui) -> (String, usize) {
    ui.cx.update(|cx| (dictation_ui::clipboard_elsewhere(cx), dictation_ui::clipboard_put_back(cx)))
}

#[gpui_kit::test]
fn holding_the_right_command_key_puts_what_was_said_into_the_app_in_front_and_keeps_it(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    ui.cx.update(|cx| {
        desktop::set_permission(Permission::ControlOtherApps, Standing::Off, cx);
        desktop::set_permission(Permission::InputMonitoring, Standing::NotAsked, cx);
        desktop::read_permissions(cx);
        desktop::dictating::keep_recordings(true, cx);
    });
    turn_on(&mut ui);
    assert_eq!(
        ui.cx.read(desktop::permissions_asked_for),
        [Permission::ControlOtherApps, Permission::InputMonitoring],
        "turning it on asks for what it needs"
    );
    open_voice_settings(&mut ui);
    assert!(ui.has(ELSEWHERE_STATUS), "and says what's missing");
    ui.cx.update(|cx| {
        desktop::set_permission(Permission::ControlOtherApps, Standing::Allowed, cx);
        desktop::set_permission(Permission::InputMonitoring, Standing::Allowed, cx);
        desktop::read_permissions(cx);
    });
    ui.wait("nothing to be missing", |ui| !ui.has(ELSEWHERE_STATUS));
    ui.press("escape");

    hold(&mut ui, true);
    assert!(!muted(&mut ui), "nothing is quieted before it's known not to be a shortcut");
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    assert!(muted(&mut ui));
    assert_eq!(windows(&mut ui), 2, "the strip floats while it dictates");
    say(&mut ui, &engine, "fix the test");
    hold(&mut ui, false);
    ui.wait("what was said to go in", |ui| !inserted(ui).is_empty());

    assert_eq!(inserted(&mut ui), ["Fix the test."]);
    ui.wait("the strip to go", |ui| windows(ui) == 1);
    assert_eq!(ui.quits(), 0, "the strip closing doesn't quit the app, as its own window closing does");
    assert_eq!(ui.view().quitting, Quitting::No);
    assert!(!muted(&mut ui));
    ui.wait("it to be kept", |_| !kept(&source).is_empty());
    let kept = kept(&source);
    let [(kept, _)] = kept.as_slice() else { panic!("{kept:#?}") };
    assert_eq!((kept.field, kept.app.as_deref()), (Field::OtherApp, Some("TextEdit")));
    assert!(kept.hints.is_empty(), "no words are favoured outside the app");
    let inserted = kept.inserted.as_ref().unwrap();
    assert_eq!((inserted.text.as_str(), inserted.by), ("Fix the test.", InsertedBy::Accessibility));
    assert_eq!(kept.ended.as_ref().unwrap().how, How::Heard);
    assert!(!close(&mut ui), "the main window waits for the background permission check");
    ui.wait("closing the main window to quit", |ui| ui.view().quitting == Quitting::Quit);
    assert!(ui.asked().is_none());
}

fn close(ui: &mut Ui) -> bool {
    VisualTestContext::from_window(ui.handle, ui.cx).simulate_close()
}

#[gpui_kit::test]
fn kept_in_the_menu_bar_neither_the_strip_nor_the_apps_window_closing_quits(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let (_dir, source) = direct_source(&hub);
    std::fs::write(source.paths.data_dir.join("settings.json"), r#"{"keep_in_menu_bar": true}"#).unwrap();
    let mut ui = Ui::open_on_source(cx, source);
    ui.cx.update(desktop::menu_bar::keep_running_without_an_item);
    let engine = ready(&mut ui);
    turn_on(&mut ui);

    assert!(!close(&mut ui), "the app's own window stays for later");
    ui.cx.run_until_parked();
    assert!(ui.cx.update(|cx| desktop::menu_bar::in_the_menu_bar(cx)), "the window went to the menu bar");
    dictate(&mut ui, &engine, 1);
    ui.wait("the strip to go", |ui| windows(ui) == 1);

    assert_eq!(inserted(&mut ui), ["Fix the test."]);
    assert_eq!(ui.quits(), 0);
}

fn strip(ui: &mut Ui) -> AnyWindowHandle {
    let main = ui.handle.window_id();
    let strips: Vec<AnyWindowHandle> =
        ui.cx.update(|cx| cx.windows().into_iter().filter(|window| window.window_id() != main).collect());
    let [strip] = strips[..] else { panic!("no one strip floats: {strips:?}") };
    strip
}

#[gpui_kit::test]
fn a_microphone_unplugged_during_a_hold_says_so_in_the_strip_and_inserts_nothing(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    super::microphone::choose_desk(&mut ui);
    turn_on(&mut ui);
    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    ui.wait("the strip", |ui| windows(ui) == 2);

    let unplugged = sound::MicrophoneError::Disconnected("Desk".into());
    ui.cx.update(|cx| dictation_ui::lose_the_microphone(unplugged, cx));

    ui.wait("the strip to say so", |ui| ui.cx.read(dictation_ui::microphone_disconnected_elsewhere));
    hold(&mut ui, false);
    ui.cx.executor().advance_clock(Duration::from_secs(3));
    ui.cx.run_until_parked();
    assert_eq!(windows(&mut ui), 1);
    assert!(inserted(&mut ui).is_empty());
}

#[gpui_kit::test]
fn the_strip_takes_no_clicks_and_nothing_is_asked_over_it(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    turn_on(&mut ui);
    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    let strip = strip(&mut ui);

    // As if it had been made the window in front, which letting clicks through keeps a click from doing.
    strip.update(ui.cx, |_, window, _| window.activate_window()).unwrap();
    ui.cx.update(|cx| cx.dispatch_action(&desktop::About));
    ui.cx.run_until_parked();

    assert!(ui.cx.update(|cx| dictation_ui::floats_apart(strip.window_id(), cx)));
    assert!(ui.has("told-ok"), "what's told is told over the app's window");
    let over_the_strip = strip.update(ui.cx, |_, window, cx| look::dialog_open(window, cx)).unwrap();
    assert!(!over_the_strip);
}

#[gpui_kit::test]
fn another_key_while_its_held_leaves_nothing_in_quieted_or_kept(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    let source = ui.source().clone();
    let engine = ready(&mut ui);
    ui.cx.update(|cx| desktop::dictating::keep_recordings(true, cx));
    turn_on(&mut ui);

    // A shortcut, before it dictates.
    hold(&mut ui, true);
    say(&mut ui, &engine, "fix");
    ui.cx.update(dictation_ui::press_another_key);
    ui.cx.run_until_parked();
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    hold(&mut ui, false);
    // Once it dictates, then a key.
    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    assert!(muted(&mut ui));
    say(&mut ui, &engine, "fix the test");
    ui.cx.update(dictation_ui::press_another_key);
    ui.cx.run_until_parked();
    hold(&mut ui, false);
    ui.wait("the cancelled one to be kept", |_| !kept(&source).is_empty());

    assert!(inserted(&mut ui).is_empty());
    assert!(!muted(&mut ui), "what was quieted is put back");
    let kept = kept(&source);
    let [(kept, _)] = kept.as_slice() else { panic!("only the one that dictated is kept: {kept:#?}") };
    assert_eq!((kept.ended.as_ref().unwrap().how, kept.inserted.as_ref()), (How::Cancelled, None));
}

#[gpui_kit::test]
fn where_the_system_gives_no_field_to_dictate_into_nothing_dictates(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    ui.cx.update(|cx| dictation_ui::focus_another_app(None, cx));

    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    let quieted = muted(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hold(&mut ui, false);

    assert!(!quieted, "nothing dictates while the key is held");
    assert!(inserted(&mut ui).is_empty());
}

#[gpui_kit::test]
fn whats_pasted_has_the_clipboard_put_back_a_second_later(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    ui.cx.update(dictation_ui::paste_into_other_apps);

    dictate(&mut ui, &engine, 1);
    let before = clipboard(&mut ui);
    ui.cx.executor().advance_clock(Duration::from_secs(1));
    ui.cx.run_until_parked();

    assert_eq!(before, ("Fix the test.".to_string(), 0), "not before the app has had a second to read it");
    assert_eq!(clipboard(&mut ui), (dictation_ui::COPIED_ELSEWHERE.to_string(), 1));
}

#[gpui_kit::test]
fn pasted_twice_within_the_second_what_was_copied_is_what_comes_back(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    ui.cx.update(dictation_ui::paste_into_other_apps);

    dictate(&mut ui, &engine, 1);
    ui.cx.executor().advance_clock(Duration::from_millis(500));
    dictate(&mut ui, &engine, 2);
    ui.cx.executor().advance_clock(Duration::from_millis(500));
    ui.cx.run_until_parked();
    let at_the_first_ones_second = clipboard(&mut ui);
    ui.cx.executor().advance_clock(Duration::from_secs(1));
    ui.cx.run_until_parked();

    assert_eq!(at_the_first_ones_second, ("Fix the test.".to_string(), 0), "the second paste is still being read");
    assert_eq!(clipboard(&mut ui), (dictation_ui::COPIED_ELSEWHERE.to_string(), 1), "put back once");
}

#[gpui_kit::test]
fn copied_between_two_pastes_within_the_second_the_new_copy_is_what_comes_back(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    ui.cx.update(dictation_ui::paste_into_other_apps);

    dictate(&mut ui, &engine, 1);
    ui.cx.update(|cx| dictation_ui::copy_elsewhere("Copied since", cx));
    dictate(&mut ui, &engine, 2);
    ui.cx.executor().advance_clock(Duration::from_secs(1));
    ui.cx.run_until_parked();

    assert_eq!(clipboard(&mut ui), ("Copied since".to_string(), 1), "what was copied last, put back once");
}

#[gpui_kit::test]
fn one_of_the_apps_fields_starting_to_dictate_ends_dictating_into_another_app(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    // Closing Settings reloads the draft. Until it arrives, the composer ignores Option-Space.
    ui.wait_for_editable_draft();
    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();

    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    hold(&mut ui, false);
    ui.cx.run_until_parked();

    assert!(dictating(&mut ui), "the field goes on");
    assert!(inserted(&mut ui).is_empty(), "what the key had heard is dropped");
}

#[gpui_kit::test]
fn holding_the_key_ends_what_one_of_the_apps_fields_was_dictating(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    ui.wait_for_editable_draft();
    hold_option_space(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    hold(&mut ui, true);
    let field_before_it_dictates = dictating(&mut ui);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    let field_after = dictating(&mut ui);
    say(&mut ui, &engine, "fix the test");
    hold(&mut ui, false);
    ui.wait("what was said to go in", |ui| !inserted(ui).is_empty());

    assert!(field_before_it_dictates, "a press that could still be a shortcut leaves the field alone");
    assert!(!field_after);
    assert_eq!(inserted(&mut ui), ["Fix the test."]);
}

#[gpui_kit::test]
fn a_shortcut_while_what_was_said_is_finishing_leaves_it_to_go_in(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    turn_on(&mut ui);
    hold(&mut ui, true);
    ui.cx.executor().advance_clock(RIGHT_COMMAND_DICTATES_AFTER);
    ui.cx.run_until_parked();
    say(&mut ui, &engine, "fix the test");

    // Let go of, and then a shortcut with the same key, before the last words are heard.
    ui.cx.update(|cx| {
        dictation_ui::hold_right_command(false, cx);
        dictation_ui::hold_right_command(true, cx);
        dictation_ui::press_another_key(cx);
        dictation_ui::hold_right_command(false, cx);
    });
    ui.wait("what was said to go in", |ui| !inserted(ui).is_empty());

    assert_eq!(inserted(&mut ui), ["Fix the test."]);
}
