use gpui_kit::TestAppContext;
use protocol::model::SessionStatus;
use test_hub::TestHub;

use crate::support::{Ui, open_on_the_chat, sidebar_row, with_a_chat};

#[gpui_kit::test]
fn the_last_visit_is_first_and_an_exact_command_beats_a_partial_workspace(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let first = with_a_chat(&hub, &project, "oak");
    let second = with_a_chat(&hub, &project, "maple");
    with_a_chat(&hub, &project, "newer");
    hub.update_workspace(&first, |w| w.title = protocol::model::Title::from_first_line("New workspace setup"));
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.pane().is_some());
    ui.click(sidebar_row(&first));
    ui.click(sidebar_row(&second));
    ui.press("secondary-k");
    assert!(ui.has_dialog());
    ui.press("enter");
    ui.wait("the previous workspace", |ui| ui.view().selected() == Some(&first));
    ui.press("secondary-k");
    ui.input("new workspace");
    ui.press("enter");
    ui.wait("the creation dialog", |ui| ui.has("new-workspace-create"));
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    ui.press("secondary-k");
    ui.input("> settings");
    ui.press("enter");
    ui.wait("Settings", |ui| ui.has("settings-back"));
}

#[gpui_kit::test]
fn shortcut_lookup_from_help_and_the_palette_searches_without_running_the_action(cx: &mut TestAppContext) {
    let (hub, chat) = crate::support::one_chat(SessionStatus::Idle, Vec::new());
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    ui.click("help");
    ui.click_menu_item("Keyboard shortcuts…");
    ui.wait("shortcut reference", |ui| ui.has("keyboard-shortcuts"));
    let first = ui.labels_in("keyboard-shortcuts");
    ui.press("pagedown");
    assert_ne!(first, ui.labels_in("keyboard-shortcuts"));
    ui.press("pageup");
    assert_eq!(first, ui.labels_in("keyboard-shortcuts"));
    ui.press("pagedown");
    ui.input("prompt");
    let labels = ui.labels_in("keyboard-shortcuts");
    for action in ["Queue a prompt", "Previous prompt", "Next prompt"] {
        assert!(labels.iter().any(|label| label.starts_with(action)), "{labels:?}");
    }
    ui.press("enter");
    assert!(ui.has("keyboard-shortcuts"));
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    ui.press("secondary-k");
    ui.input("> shortcuts");
    ui.press("enter");
    ui.wait("shortcut reference", |ui| ui.has("keyboard-shortcuts"));
    ui.input(if cfg!(target_os = "macos") { "Cmd-F" } else { "Ctrl+F" });
    let labels = ui.labels_in("keyboard-shortcuts");
    for action in ["Find in this chat", "Find in a file or diff", "Search settings"] {
        assert!(labels.iter().any(|label| label.starts_with(action)), "{labels:?}");
    }
    assert!(!labels.iter().any(|label| label.starts_with("Search transcripts")), "{labels:?}");
    ui.press("secondary-a");
    ui.input("model picker");
    let labels = ui.labels_in("keyboard-shortcuts");
    for action in [
        "Open the model picker",
        "Browse levels",
        "Highlight a choice",
        "Move between models, effort and speed",
        "Apply the highlighted choice",
        "Clear search or close the picker",
    ] {
        assert!(labels.iter().any(|label| label.starts_with(action)), "{labels:?}");
    }
    ui.press("secondary-a");
    ui.input("Shift-Tab");
    let labels = ui.labels_in("keyboard-shortcuts");
    assert!(labels.iter().any(|label| label.starts_with("Move between models, effort and speed")), "{labels:?}");
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    assert!(!ui.has("find-bar"));
}
