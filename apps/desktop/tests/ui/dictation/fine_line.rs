use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Focusable as _, KeyDownEvent, KeyUpEvent, Keystroke, PlatformInput, TestAppContext};
use protocol::model::SessionStatus;
use test_hub::TestHub;

use super::microphone::choose_desk;
use super::support::{ended, hear, hearing, open_on_a_chat, ready, say, sent};
use crate::support::{Ui, open_on_the_chat};

#[gpui_kit::test]
fn a_keyboard_started_recording_keeps_escape_and_typing_in_the_input(cx: &mut TestAppContext) {
    // Several agents, so the new-workspace dialog draws its agent picker before the model picker.
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let engine = ready(&mut ui);
    ui.input("Keep this");
    ui.press_at_once(&["tab", "tab", "tab", "tab"]);
    assert_eq!(
        ui.cx.update_window(ui.handle, |_, window, _| window.find("dictate").focused()).unwrap(),
        Some(true),
        "Tab reaches the microphone after Attach, Model and Conversation mode"
    );
    press_control(&mut ui, "space");
    assert!(ui.has(dictation_ui::STOP));
    let pane = ui.pane().unwrap();
    assert!(
        ui.cx
            .update_window(ui.handle, |_, window, cx| pane.read(cx).composer().focus_handle(cx).is_focused(window))
            .unwrap(),
        "recording starts with the input focused"
    );
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");

    press_control(&mut ui, "escape");

    assert!(!ui.has(dictation_ui::STOP), "Escape reaches the field after its microphone disappears");
    ui.input(" here");
    assert_eq!(ui.composer_text(), "Keep this here");

    ui.open_new_workspace();
    ui.input("Keep the prompt");
    ui.press_at_once(&["tab", "tab", "tab", "tab"]);
    assert_eq!(
        ui.cx
            .update_window(ui.handle, |_, window, _| window.within("new-workspace").find("dictate").focused())
            .unwrap(),
        Some(true),
        "the dialog adds an agent picker before the model"
    );
    press_control(&mut ui, "space");
    assert!(ui.has(dictation_ui::STOP));
    press_control(&mut ui, "escape");
    assert!(ui.has_dialog() && !ui.has(dictation_ui::STOP));
    ui.input(" here");
    assert_eq!(ui.dialog_text(), "Keep the prompt here");
}

/// Presses `key` without forcing a whole-window redraw, which could repair focus left on a removed button.
fn press_control(ui: &mut Ui<'_>, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap();
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke: keystroke.clone(),
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
    ui.frame();
}

#[gpui_kit::test]
fn recording_replaces_the_toolbar_and_restores_it_after_finish_or_cancel(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    let engine = ready(&mut ui);
    ui.input("Keep this");
    ui.click("dictate");

    for id in ["add", "model-picker", "send", "dictate"] {
        assert!(!ui.has(id), "{id} is unrelated to recording");
    }
    assert!(ui.has(dictation_ui::CANCEL) && ui.has(dictation_ui::STOP));
    say(&mut ui, &engine, "fix the test");
    hearing(&mut ui, "fix");
    ui.click(dictation_ui::STOP);
    ended(&mut ui);

    assert_eq!(ui.composer_text(), "Keep this Fix the test.");
    assert!(!sent(&ui));
    for id in ["add", "model-picker", "send", "dictate"] {
        assert!(ui.has(id), "{id} returns after recording");
    }
    ui.click("dictate");
    say(&mut ui, &engine, "in hub");
    hearing(&mut ui, "in");
    ui.click(dictation_ui::CANCEL);
    ui.input(" here");
    assert_eq!(ui.composer_text(), "Keep this Fix the test. here", "cancel restores text and input focus");
    assert!(ui.has("send") && !ui.has(dictation_ui::STOP));
}

#[gpui_kit::test]
fn the_line_shows_only_once_a_slow_microphone_has_opened(cx: &mut TestAppContext) {
    let (_hub, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    choose_desk(&mut ui);
    ui.allow_motion();
    ui.cx.update(desktop::dictating::hold_openings);

    ui.click("dictate");
    ui.settle(Duration::from_millis(20));
    hear(&mut ui, &[0.1; 480]);
    let while_opening = ui.play(Duration::from_millis(200));
    ui.cx.update(desktop::dictating::finish_openings);

    assert_eq!(while_opening, 0, "no line while the microphone opens");
    ui.wait("the opened microphone to show the line", |ui| ui.play(Duration::from_millis(20)) > 0);
}

#[gpui_kit::test]
fn the_line_moves_with_audio_and_rests_in_silence_after_cancel_and_under_reduce_motion(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat(cx);
    ready(&mut ui);
    ui.allow_motion();
    ui.click("dictate");
    ui.settle(Duration::from_millis(20));
    assert_eq!(ui.play(Duration::from_millis(20)), 0, "listening in silence has no loop");
    hear(&mut ui, &[0.1; 480]);
    ui.wait("audio to wake the line", |ui| ui.play(Duration::from_millis(20)) > 0);
    assert!(ui.play(Duration::from_millis(200)) > 0, "a sustained sound keeps its ripple moving");

    hear(&mut ui, &[0.0; 480]);
    ui.settle(Duration::from_millis(20));
    assert_eq!(ui.play(Duration::from_millis(20)), 0);
    ui.cx.update(|cx| cx.set_reduce_motion(true));
    hear(&mut ui, &[0.1; 480]);
    ui.settle(Duration::from_millis(20));
    assert_eq!(ui.play(Duration::from_millis(200)), 0, "Reduce Motion keeps the trace still");
    ui.click(dictation_ui::CANCEL);
    ui.allow_motion();
    ui.settle(Duration::from_millis(20));
    assert_eq!(ui.play(Duration::from_millis(200)), 0, "cancellation leaves no animation behind");
}
