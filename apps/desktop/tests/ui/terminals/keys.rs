use desktop::workspace_pane::Showing;
use gpui_kit::{Action, AppContext as _, ClipboardItem, TestAppContext};
use protocol::model::WorkspaceStatus;

use super::selecting::with_a_made_up_terminal;
use super::{
    rows, showing, terminal_environment, type_keys, type_line, type_text, wait_for_a_row, wait_for_the_prompt,
    with_a_terminal,
};
use crate::support::{TestDaemon, Ui};

/// Each prints what only it prints.
#[derive(Clone, Copy, Debug)]
enum Reaching {
    /// Typed in a terminal opened from the `+`, which has the keys.
    Typed,
    /// Off the Mac, where Ctrl-W closes a chat, in a terminal it deletes the word before it.
    CtrlW,
    /// Off the Mac it's Copy everywhere else, but here it interrupts the program.
    CtrlC,
    /// Command-Backspace, Command-Left and Command-Right, and Option-Left and Option-Right edit the shell's line as in
    /// Ghostty.
    GhosttysMacKeys,
    ThePasteKey,
    TheEditMenusPaste,
    /// Ctrl-Tab goes round the chats to the terminals and back.
    BackFromTheChat,
}

impl Reaching {
    fn keys(self, ui: &mut Ui<'_>) {
        match self {
            Reaching::Typed => type_line(ui, "echo typed"),
            Reaching::CtrlW => {
                type_text(ui, "echo worded there");
                type_keys(ui, &["ctrl-w", "enter"]);
            }
            Reaching::CtrlC => {
                type_line(ui, "tr a b");
                // Once the program is running, since the interrupt goes to whatever is in front as the key is pressed.
                // A row only `tr` prints shows it's running.
                type_line(ui, "aaa");
                wait_for_a_row(ui, "CtrlC: the program to be running", "bbb");
                ui.press("ctrl-c");
                // Once the shell is back, since a program reading as the interrupt ends it takes a line that's
                // already whole with it.
                wait_for_the_prompt(ui);
                type_line(ui, "echo interrupted");
            }
            Reaching::GhosttysMacKeys => {
                type_keys(ui, &["x", "x", "cmd-backspace", "o", "n", "e", "space", "t", "w", "o"]);
                type_keys(ui, &["cmd-left", "e", "c", "h", "o", "space", "alt-right", "s"]);
                type_keys(ui, &["cmd-right", "space", "x", "alt-left", "y", "enter"]);
            }
            // Quoted so the shell prints it whole, and its echo of what was pasted doesn't count.
            Reaching::ThePasteKey => {
                ui.cx.write_to_clipboard(ClipboardItem::new_string("echo pas''ted".to_owned()));
                ui.press(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-shift-v" });
                ui.press("enter");
            }
            Reaching::TheEditMenusPaste => {
                ui.cx.write_to_clipboard(ClipboardItem::new_string("echo pas''ted from the menu".to_owned()));
                crate::menus::choose(ui, "Edit", "Paste");
                ui.press("enter");
            }
            Reaching::BackFromTheChat => {
                ui.press("ctrl-tab");
                ui.wait("BackFromTheChat: the chat in front", |ui| showing(ui) == Showing::Chat);
                ui.input("next");
                assert_eq!(ui.composer_text(), "next", "BackFromTheChat: the chat's composer has the keys");
                ui.press("ctrl-tab");
                ui.wait("BackFromTheChat: the terminal in front", |ui| showing(ui) == Showing::Terminal);
                type_line(ui, "echo back''again");
            }
        }
    }

    fn prints(self) -> &'static str {
        match self {
            Reaching::Typed => "typed",
            Reaching::CtrlW => "worded",
            Reaching::CtrlC => "interrupted",
            Reaching::GhosttysMacKeys => "ones two yx",
            Reaching::ThePasteKey => "pasted",
            Reaching::TheEditMenusPaste => "pasted from the menu",
            Reaching::BackFromTheChat => "backagain",
        }
    }
}

/// Each waits for the row only it prints, a line of a few words, so the terminal has little to draw again.
#[gpui_kit::test]
fn whats_typed_and_pasted_in_a_terminal_reaches_its_shell(cx: &mut TestAppContext) {
    let daemon = TestDaemon::in_environment(&terminal_environment());
    let mut ui = with_a_terminal(cx, &daemon);
    let mut ways = vec![Reaching::Typed, Reaching::CtrlW, Reaching::CtrlC];
    if cfg!(target_os = "macos") {
        ways.push(Reaching::GhosttysMacKeys);
    }
    ways.extend([Reaching::ThePasteKey, Reaching::TheEditMenusPaste, Reaching::BackFromTheChat]);

    for way in ways {
        way.keys(&mut ui);

        wait_for_a_row(&mut ui, &format!("{way:?}: what the shell printed"), way.prints());
        assert_eq!(showing(&ui), Showing::Terminal, "{way:?}: the terminal is still in front");
    }
    tab_and_shift_tab_reach_the_program(&mut ui);
    the_file_menu_archives_the_workspace_a_terminal_is_in(&mut ui);
}

/// The kit has them move the keys everywhere else. `cat` gives back each line it reads, so a tab shows where it took
/// the cursor.
fn tab_and_shift_tab_reach_the_program(ui: &mut Ui<'_>) {
    let tabbed = |ui: &Ui<'_>, text: &str| rows(ui).iter().filter(|row| row.trim_end() == text).count() == 2;

    type_keys(ui, &["c", "a", "t", "enter", "tab", "x", "enter"]);
    ui.wait("Tab: the tabbed line, as typed and as given back", |ui| tabbed(ui, "        x"));
    type_keys(ui, &["shift-tab", "enter", "y", "enter"]);

    ui.wait("Shift-Tab: the line after it, as typed and as given back", |ui| tabbed(ui, "y"));
}

/// Archive's key is a terminal's Select All off the Mac.
fn the_file_menu_archives_the_workspace_a_terminal_is_in(ui: &mut Ui<'_>) {
    crate::menus::choose(ui, "File", "Archive Workspace");

    ui.wait("it to be archived", |ui| {
        ui.view().records().workspaces().iter().all(|w| w.status == WorkspaceStatus::Archived)
    });
}

/// The terminal's Copy, Paste and Select All count only on the app's keys, since off the Mac the kit binds Ctrl-C to
/// Copy. The app decides which keys are bound, so an in-memory hub's terminal does.
#[gpui_kit::test]
fn a_terminal_leaves_its_program_every_key_but_those_the_app_binds(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_made_up_terminal(cx);
    let close = if cfg!(target_os = "macos") { "cmd-w" } else { "ctrl-shift-w" };

    let bound = crate::menus::every_key_bound_where_focus_is(&mut ui);
    assert!(bound.iter().any(|(_, action)| action.partial_eq(&desktop::CloseChat)), "it finds the app's keys too");

    for (keys, action) in &bound {
        let held = keys.modifiers;
        // Shift with a bracket comes as the brace it types, with Shift taken off.
        let shifted = held.shift || ["{", "}"].contains(&keys.key.as_str());
        let apps = if cfg!(target_os = "macos") { held.platform } else { held.control && shifted };
        let between_tabs = held.control && keys.key == "tab";
        let terminals_action = action.name().starts_with("terminal::");
        assert!(apps || between_tabs || terminals_action, "{keys:?} is bound to {} in a terminal", action.name());
    }
    for (key, action) in [(close, &desktop::CloseChat as &dyn Action), ("ctrl-tab", &desktop::NextChat)] {
        let bound = crate::menus::bound_where_focus_is(&mut ui, key);
        assert!(bound.is_some_and(|bound| bound.partial_eq(action)), "{key} is the app's");
    }
}

/// The app decides which chat shows, so an in-memory hub's terminal does.
#[gpui_kit::test]
fn stop_agent_is_left_to_the_chat_showing(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_made_up_terminal(cx);
    let can_stop = |ui: &mut Ui<'_>| {
        ui.frame();
        ui.cx.update(|cx| cx.is_action_available(&desktop::StopAgent))
    };
    assert!(!can_stop(&mut ui));

    ui.press("ctrl-tab");

    ui.wait("the chat in front", |ui| showing(ui) == Showing::Chat);
    assert!(can_stop(&mut ui));
}

#[gpui_kit::test]
fn a_terminal_is_shown_only_while_its_in_front(cx: &mut TestAppContext) {
    let (_hub, mut ui) = with_a_made_up_terminal(cx);
    let view = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.terminal()).unwrap();
    let shown = |ui: &Ui<'_>| ui.cx.read_entity(&view, |view, _| view.open_terminal().shown());
    assert!(shown(&ui));

    ui.press("ctrl-tab");
    ui.wait("the chat in front", |ui| showing(ui) == Showing::Chat);
    let behind_the_chat = shown(&ui);
    ui.press("ctrl-tab");
    ui.wait("the terminal in front again", |ui| showing(ui) == Showing::Terminal);

    assert!(!behind_the_chat);
    assert!(shown(&ui));
}
