use desktop::app::Linking;
use desktop::workspace_pane::Showing;
use gpui_kit::{AppContext as _, SharedString, TestAppContext, WeakEntity};
use protocol::terminal::TerminalExit;
use protocol::worker::terminals::TerminalStop;
use terminal_view::TerminalView;
use test_hub::WorkerAnswer;

use crate::support::{TestDaemon, Ui, hub_environment};

/// `/bin/sh`, so it's the same shell for everyone, with the prompt these tests wait for. It's through a stand-in for a
/// login shell that reads none of the machine's setup.
pub(super) fn terminal_environment() -> process::testing::WholeEnvironment {
    let mut environment = hub_environment();
    #[cfg(unix)]
    environment.set("SHELL", process::testing::login_shell());
    environment
}

pub(super) fn with_a_terminal<'a>(cx: &'a mut TestAppContext, daemon: &TestDaemon) -> Ui<'a> {
    let mut ui = Ui::open_with_a_repository(cx, daemon);
    ui.new_workspace();
    ui.pick_item("new-tab", "New terminal");
    wait_for_the_prompt(&mut ui);
    ui
}

/// What's typed before it is echoed as it arrives, so what it prints would follow the prompt on the same row, where a
/// shell such as dash starts slowly.
pub(super) fn wait_for_the_prompt(ui: &mut Ui<'_>) {
    ui.wait("the shell's prompt", |ui| {
        ui.has(terminal_view::SHOWN_ID) && rows(ui).iter().any(|row| row.trim_end().ends_with(['$', '#']))
    });
}

/// Elsewhere the terminal's program takes Ctrl-W.
const CLOSE: &str = if cfg!(target_os = "macos") { "cmd-w" } else { "ctrl-shift-w" };

pub(super) fn type_keys(ui: &mut Ui<'_>, keys: &[&str]) {
    for key in keys {
        ui.press(key);
    }
}

pub(super) fn type_text(ui: &mut Ui<'_>, text: &str) {
    let typed = Vec::from_iter(text.chars().map(|key| if key == ' ' { "space".to_owned() } else { key.to_string() }));
    type_keys(ui, &Vec::from_iter(typed.iter().map(String::as_str)));
}

pub(super) fn type_line(ui: &mut Ui<'_>, line: &str) {
    type_text(ui, line);
    ui.press("enter");
}

/// Waits for a row that's only `text`, as the shell prints it, which the row with the command typed for it never is.
pub(super) fn wait_for_a_row(ui: &mut Ui<'_>, what: &str, text: &str) {
    ui.wait(what, |ui| rows(ui).iter().any(|row| row.trim_end() == text));
}

pub(super) fn rows(ui: &Ui<'_>) -> Vec<String> {
    let Some(terminal) = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.terminal()) else { return Vec::new() };
    ui.cx.read_entity(&terminal, |t, _| t.rows())
}

pub(super) fn showing(ui: &Ui<'_>) -> Showing {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.showing())
}

/// It shouldn't outlive the terminal, since the terminal it holds keeps client-core's copy of all it shows.
fn view(ui: &Ui<'_>) -> WeakEntity<TerminalView> {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.terminal()).unwrap().downgrade()
}

fn type_echo_hi(ui: &mut Ui<'_>) {
    type_line(ui, "echo hi");
    wait_for_a_row(ui, "what the shell printed", "hi");
}

fn the_composer_has_the_keys(ui: &mut Ui<'_>, case: &str) {
    let before = ui.composer_text();
    ui.input("next");
    assert_eq!(ui.composer_text(), format!("{before}next"), "{case}: the chat's composer has the keys");
}

/// Each way is taken in turn, in one window: its shell ending, closing it, and one ending in a workspace behind, whose
/// pane isn't drawn, so the keys stay with the workspace that is.
#[gpui_kit::test]
fn a_terminal_that_ends_takes_its_tab_with_it_and_leaves_the_keys_to_the_chat(cx: &mut TestAppContext) {
    let daemon = TestDaemon::in_environment(&terminal_environment());
    let mut ui = with_a_terminal(cx, &daemon);

    its_shell_ending(&mut ui, &daemon);
    closing_one_opened_with_its_key(&mut ui, &daemon);
    ending_in_a_workspace_behind(&mut ui, &daemon);
}

/// Only a chat in the window in front is read, so the window is brought there first.
fn its_shell_ending(ui: &mut Ui<'_>, daemon: &TestDaemon) {
    let workspace = ui.view().selected().cloned().unwrap();
    let view = view(ui);
    ui.bring_to_front();
    let chat = ui.active_chat();
    let client = daemon.client();
    client.chat_prompt(&chat, "say:while the terminal was in front", None).unwrap();
    let finished_unread = |_: &mut Ui<'_>| {
        test_hub::chat_meta(&client, &chat).unread()
            && test_hub::listed_chat(&client, &chat).activity.status
                == protocol::client::chat_controls::ChatStatus::Idle
    };
    ui.wait("exit: the reply, finished and unread behind the terminal", finished_unread);

    type_line(ui, "exit");

    ui.wait("exit: the chat in front, with no terminal", |ui| showing(ui) == Showing::Chat && ui.pane().is_some());
    crate::support::wait_until("exit: the terminal's record to go", || {
        test_hub::listed_terminals(&client, &workspace).is_empty()
    });
    ui.wait("exit: the reply to be read", |_| !test_hub::chat_meta(&client, &chat).unread());
    assert!(!ui.has(terminal_view::SHOWN_ID), "exit: the terminal is gone");
    the_composer_has_the_keys(ui, "exit");
    ui.wait("exit: the view to be let go", |_| view.upgrade().is_none());
}

fn closing_one_opened_with_its_key(ui: &mut Ui<'_>, daemon: &TestDaemon) {
    ui.press("secondary-shift-t");
    wait_for_the_prompt(ui);
    type_echo_hi(ui);
    let workspace = ui.view().selected().cloned().unwrap();
    assert_eq!(test_hub::listed_terminals(&daemon.client(), &workspace).len(), 1);
    let file = crate::menus::items(ui, "File");
    assert!(file.iter().any(|item| item == "Close Terminal"), "it closes the terminal, not the chat behind it");
    let view = view(ui);

    ui.press(CLOSE);

    let client = daemon.client();
    ui.wait("closing: the chat in front", |ui| showing(ui) == Showing::Chat);
    crate::support::wait_until("closing: the terminal to close", || {
        test_hub::listed_terminals(&client, &workspace).is_empty()
    });
    the_composer_has_the_keys(ui, "closing");
    ui.wait("closing: the view to be let go", |_| view.upgrade().is_none());
}

fn ending_in_a_workspace_behind(ui: &mut Ui<'_>, daemon: &TestDaemon) {
    let behind = ui.view().selected().cloned().unwrap();
    ui.pick_item("new-tab", "New terminal");
    ui.wait("behind: the terminal to show", |ui| ui.has(terminal_view::SHOWN_ID));
    ui.new_workspace();
    let pane = ui.view().panes.get(&behind).cloned().unwrap();
    ui.wait("behind: only the terminals still followed", |ui| {
        let view = ui.view();
        view.records().workspace_detail(&behind).is_none() && view.records().terminals_loaded(&behind)
    });
    let terminal = test_hub::listed_terminals(&daemon.client(), &behind)[0].id.clone();

    daemon.client().terminal_close(&terminal).unwrap();

    ui.wait("behind: the chat in front behind", |ui| ui.cx.read_entity(&pane, |p, _| p.showing()) == Showing::Chat);
    ui.wait("behind: the last terminal released", |ui| !ui.view().records().terminals_loaded(&behind));
    the_composer_has_the_keys(ui, "behind: the composer on screen");
}

/// While the shell is still listed, closing its tab again must go through the view that holds its earlier input.
#[gpui_kit::test]
fn closing_a_terminal_twice_keeps_its_view_until_the_shell_ends(cx: &mut TestAppContext) {
    let (hub, mut ui) = super::selecting::with_a_made_up_terminal(cx);
    let original = view(&ui);
    let id = ui.cx.read_entity(&original.upgrade().unwrap(), |t, _| t.open_terminal().id().clone());
    let tab = SharedString::from(format!("terminal-{id}"));
    let worker = hub.worker(ui.view().selected().unwrap());
    // As a worker answers, before the shell ends.
    worker.on(|_: &TerminalStop| Some(WorkerAnswer::Now(Ok(()))));
    let stops = || worker.asked::<TerminalStop>().len();

    ui.press(CLOSE);
    ui.wait("the first stop with the chat in front", |ui| stops() == 1 && showing(ui) == Showing::Chat);
    ui.hover(tab.clone());
    ui.click(SharedString::from(format!("close-terminal-{id}")));
    ui.wait("the second stop", |_| stops() == 2);

    assert_eq!(showing(&ui), Showing::Chat);
    let hidden = original.upgrade().expect("the tab lost its view before the shell ended");
    assert!(!ui.cx.read_entity(&hidden, |t, _| t.open_terminal().shown()));
    drop(hidden);
    ui.click(tab);
    ui.wait("the terminal in front again", |ui| showing(ui) == Showing::Terminal);
    assert!(view(&ui) == original, "the pane kept the same view");

    worker.end_terminal(&id, TerminalExit { code: Some(0) });
    ui.wait("the exit to release the view", |ui| showing(ui) == Showing::Chat && original.upgrade().is_none());
}

/// The worker keeps the shell through a crash. A full stop ends the shell, but the workspace stays on screen
/// and its tabs still take input while the app reconnects.
#[gpui_kit::test]
fn a_terminal_carries_on_as_the_hub_restarts_and_a_tab_brought_in_front_of_it_takes_the_keys(cx: &mut TestAppContext) {
    let daemon = TestDaemon::quick_to_find_hub_gone_in(terminal_environment());
    let mut ui = with_a_terminal(cx, &daemon);
    let view = view(&ui);

    let pid = daemon.crash_hub();

    ui.wait_for_new_hub(&daemon, pid);
    let client = daemon.client();
    let workspace = ui.view().selected().cloned().unwrap();
    ui.wait("the terminal to be open on the new hub", |_| test_hub::listed_terminals(&client, &workspace).len() == 1);
    assert_eq!(showing(&ui), Showing::Terminal, "hub.log:\n{}", daemon.hub_log());
    assert!(self::view(&ui) == view, "the same view, taken up again");
    // What's typed before the view's copy follows the terminal on the new hub is dropped, as over a lost connection.
    ui.wait("the view to follow the terminal on the new hub", |ui| {
        ui.cx.read_entity(&view.upgrade().unwrap(), |view, _| view.open_terminal().connected())
    });
    type_echo_hi(&mut ui);

    let chat = ui.active_chat();
    let pid = daemon.client().hub_status().unwrap().pid;
    // Clicked before anything else runs, so the app is surely still connecting.
    ui.cx.update(|cx| ui.view.update(cx, |view, cx| view.restart_hub(pid, cx)));
    assert!(matches!(ui.view().linking(), Linking::Connecting));
    ui.click(SharedString::from(format!("chat-{chat}")));
    ui.input("kept");

    assert_eq!(showing(&ui), Showing::Chat);
    assert_eq!(ui.composer_text(), "kept");
    ui.wait_for_new_hub(&daemon, pid);
    assert_eq!(showing(&ui), Showing::Chat);
    the_composer_has_the_keys(&mut ui, "reconnected");
}
