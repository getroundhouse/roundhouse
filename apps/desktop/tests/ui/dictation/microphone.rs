use desktop::dictating::microphone_lists;
use desktop::workspace_pane::MICROPHONE;
use gpui_kit::TestAppContext;
use sound::{MicrophoneChoice, Microphones};

use super::holding_space::{hold_on_to_dictate, hold_space_to_listen};
use super::keeping::kept;
use super::support::{dictating, ended, let_go, open_on_a_chat, open_voice_settings, ready, say};
use crate::support::Ui;

const PICKER: &str = "settings-microphone";

fn inputs(ui: &mut Ui, connected: bool) {
    let mut devices = Microphones {
        default_name: Some("Headset".into()),
        inputs: vec![MicrophoneChoice { id: "1".into(), name: "Headset".into() }],
    };
    if connected {
        devices.inputs.push(MicrophoneChoice { id: "2".into(), name: "Desk".into() });
    }
    ui.cx.update(|cx| desktop::dictating::show_microphones(devices, cx));
    ui.frame();
}

pub(super) fn choose_desk(ui: &mut Ui) {
    inputs(ui, true);
    ui.right_click(MICROPHONE);
    ui.click_menu_item("Desk");
}

pub(super) fn disconnect_chosen(ui: &mut Ui) {
    choose_desk(ui);
    inputs(ui, false);
}

#[gpui_kit::test]
fn holding_space_with_a_missing_mic_explains_how_to_change_it_and_leaves_the_draft(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    disconnect_chosen(&mut ui);
    ui.input("A draft");

    hold_space_to_listen(&mut ui);
    assert_eq!(ui.view().error, None);
    hold_on_to_dictate(&mut ui);
    let_go(&mut ui);

    ui.wait("the missing input to be reported", |ui| ui.view().error.is_some() && !dictating(ui));
    assert_eq!(ui.composer_text(), "A draft");
    assert_eq!(
        ui.view().error.as_deref(),
        Some("Desk is disconnected. Reconnect it or choose another microphone in Settings › Voice.")
    );
}

#[gpui_kit::test]
fn choosing_in_the_composer_keeps_the_draft_and_changes_the_setting_without_recording(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    inputs(&mut ui, true);
    ui.input("A draft");
    assert_eq!(ui.cx.read(microphone_lists), 0);
    ui.right_click(MICROPHONE);
    ui.click_menu_item("Desk");
    assert_eq!(ui.cx.read(microphone_lists), 1);

    assert!(!dictating(&mut ui));
    assert_eq!(ui.composer_text(), "A draft");
    open_voice_settings(&mut ui);
    assert!(ui.shows_label(PICKER, "Microphone: Desk"));
    assert_eq!(ui.cx.read(microphone_lists), 1, "showing the saved mic needs no list");
    ui.pick_item(PICKER, "System default (Headset)");
    assert_eq!(ui.cx.read(microphone_lists), 2, "each menu gets a fresh list");
    inputs(&mut ui, false);
    assert!(ui.shows_label(PICKER, "Microphone: System default"));
    assert!(!ui.has("microphone-missing"));
}

#[gpui_kit::test]
fn changing_the_microphone_between_recordings_keeps_the_first_transcript(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    inputs(&mut ui, true);
    ui.click(MICROPHONE);
    assert!(dictating(&mut ui));

    say(&mut ui, &engine, "fix the test");
    ui.click(dictation_ui::STOP);
    ended(&mut ui);
    assert_eq!(ui.composer_text(), "Fix the test.");

    let source = ui.source().clone();
    ui.cx.update(|cx| desktop::dictating::keep_recordings(true, cx));
    disconnect_chosen(&mut ui);
    ui.click(MICROPHONE);
    ui.wait("the replacement picker", |ui| ui.shows_label(MICROPHONE, "Choose another microphone"));
    assert!(!dictating(&mut ui));
    ui.click_menu_item("Headset");
    assert_eq!(ui.composer_text(), "Fix the test.");
    ui.click(MICROPHONE);
    say(&mut ui, &engine, "in hub");
    ui.click(dictation_ui::STOP);
    ended(&mut ui);
    assert_eq!(ui.composer_text(), "Fix the test. In hub.");
    ui.wait("the second recording to be saved", |_| kept(&source).iter().any(|(item, _)| item.device.is_some()));
    let saved = kept(&source);
    assert_eq!(saved.len(), 1, "the missing microphone leaves no empty recording");
    assert_eq!(saved[0].0.device.as_ref().unwrap().name.as_deref(), Some("Headset"));
}

#[gpui_kit::test]
fn a_missing_choice_offers_inputs_in_place_and_never_starts_recording_when_choosing(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    inputs(&mut ui, true);
    open_voice_settings(&mut ui);
    ui.pick_item(PICKER, "Desk");
    ui.press("escape");
    inputs(&mut ui, false);
    open_voice_settings(&mut ui);
    ui.wait("the saved microphone to be checked", |ui| ui.has("microphone-missing"));
    assert!(ui.shows_label(PICKER, "Microphone: Desk"));
    ui.press("escape");

    ui.click(MICROPHONE);
    ui.wait("the replacement picker", |ui| ui.shows_label(MICROPHONE, "Choose another microphone"));
    assert!(!dictating(&mut ui));
    ui.click_menu_item("Headset");
    assert!(!dictating(&mut ui));
    ui.click(MICROPHONE);
    assert!(dictating(&mut ui));
}

#[gpui_kit::test]
fn reconnecting_the_chosen_microphone_restores_the_dictate_button(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    disconnect_chosen(&mut ui);
    ui.click(MICROPHONE);
    ui.wait("the replacement picker", |ui| ui.shows_label(MICROPHONE, "Choose another microphone"));
    ui.press("escape");
    inputs(&mut ui, true);

    assert!(!dictating(&mut ui));
    ui.click(MICROPHONE);
    assert!(dictating(&mut ui));
}
