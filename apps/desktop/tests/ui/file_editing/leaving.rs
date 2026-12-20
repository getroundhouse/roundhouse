//! Leaving a file typed in: for another file, a row in Changes or none, and by quitting.

#![cfg(test)]

use desktop::app::Quitting;
use desktop::workspace_pane::Showing;
use gpui_kit::{App, SharedString, TestAppContext, VisualTestContext};
use protocol::client::transcripts::Search;
use protocol::client::{ClientRequest, log};
use protocol::model::WorkspaceId;
use test_hub::HeldList;

use super::blocked::refused;
use super::editing::{Editing, PATH, at, blocked_says, editing, editing_six, numbered, open, says, where_it_is};
use crate::all_files::show_all_files;
use crate::file_lines::wait_for_the_keyboard_in_the_lines;
use crate::menus::{QUIT, choose};
use crate::subagents::showing;

/// Each way the file tab leaves a file.
#[derive(Clone, Copy, Debug)]
enum WayOut {
    AnotherFile,
    ARowInChanges,
    ClosingTheTab,
}

const WAYS_OUT: [WayOut; 3] = [WayOut::AnotherFile, WayOut::ARowInChanges, WayOut::ClosingTheTab];

impl WayOut {
    fn take(self, ui: &mut crate::support::Ui<'_>) {
        match self {
            WayOut::AnotherFile => {
                if !ui.has("all-file-src/lib.rs") {
                    ui.click("all-folder-src");
                }
                ui.click("all-file-src/lib.rs");
            }
            WayOut::ARowInChanges => {
                if !ui.has("file-src/lib.rs") {
                    ui.click("sidebar-tab-changes");
                    ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
                }
                ui.click("file-src/lib.rs");
            }
            WayOut::ClosingTheTab => {
                ui.hover("show-file-tab");
                ui.click("close-file-tab");
            }
        }
    }

    /// Shows where it starts from before anything is held, since showing the sidebar of changes reads the file again,
    /// which waits on the test's thread for a reply that's held. The keyboard goes back in the lines.
    fn ready(self, ui: &mut crate::support::Ui<'_>) {
        if let WayOut::ARowInChanges = self {
            ui.click("sidebar-tab-changes");
            ui.wait("the changes", |ui| ui.has("file-src/lib.rs"));
            ui.click("file-lines");
            wait_for_the_keyboard_in_the_lines(ui);
        }
    }

    /// Where the file tab is once it's taken.
    fn to(self) -> [Option<String>; 4] {
        let lib = Some("src/lib.rs".to_string());
        match self {
            WayOut::AnotherFile => at("src/lib.rs"),
            WayOut::ARowInChanges => [lib.clone(), None, None, lib],
            WayOut::ClosingTheTab => [None, None, None, None],
        }
    }
}

/// A refused save, then each way out. Nothing moves and nothing's sent until the edit is discarded.
#[gpui_kit::test]
fn a_file_whose_save_failed_stays_shown_by_every_way_out(cx: &mut TestAppContext) {
    let (mut e, typed) = refused(cx);

    for way in WAYS_OUT {
        way.take(&mut e.ui);
        e.ui.frame();
        assert_eq!(where_it_is(&e.ui), at(PATH), "{way:?}");
        assert_eq!(e.shown(), typed, "{way:?}");
        assert!(blocked_says(&e.ui).is_some(), "{way:?}");
        show_all_files(&mut e.ui);
    }

    assert_eq!(e.saves_made(), 1, "only the one refused");
    e.ui.click("discard");
    e.ui.wait("nothing left to save", |ui| says(ui).is_none());
    WayOut::AnotherFile.take(&mut e.ui);
    e.ui.wait("the other file", |ui| where_it_is(ui) == at("src/lib.rs"));
}

/// Each way out with something typed and no ⌘S saves it, and the file is left once it's saved.
#[gpui_kit::test]
fn each_way_out_saves_what_s_typed_and_leaves_once_it_s_saved(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));

    for (n, way) in WAYS_OUT.into_iter().enumerate() {
        let saved = e.saved();
        open(&mut e.ui, PATH, &saved);
        way.ready(&mut e.ui);
        e.type_at_the_end_of(1, "!");

        way.take(&mut e.ui);

        e.ui.wait("the way out taken", |ui| where_it_is(ui) == way.to());
        assert_eq!(e.saved(), numbered(3).replace("line 1\n", &format!("line 1{}\n", "!".repeat(n + 1))), "{way:?}");
        show_all_files(&mut e.ui);
    }
}

/// The reply to the save is held, so the file, the tab's name and the marked row stay until it comes, then move
/// together.
#[gpui_kit::test]
fn another_file_asked_for_while_a_save_is_out_shows_once_it_s_saved(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));

    for (n, way) in WAYS_OUT.into_iter().enumerate() {
        let saved = e.saved();
        open(&mut e.ui, PATH, &saved);
        way.ready(&mut e.ui);
        e.type_at_the_end_of(1, "!");
        e.held.hold();
        e.ui.press("secondary-s");
        e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));

        way.take(&mut e.ui);
        e.ui.frame();
        assert_eq!(where_it_is(&e.ui), at(PATH), "{way:?}");
        e.held.let_go();

        e.ui.wait("the way out taken", |ui| where_it_is(ui) == way.to());
        assert_eq!(e.saved(), numbered(3).replace("line 1\n", &format!("line 1{}\n", "!".repeat(n + 1))));
        show_all_files(&mut e.ui);
    }
}

/// Another tab brought in front while the save is out drops the file asked for, so the file tab doesn't come back in
/// front of it once the save is made.
#[gpui_kit::test]
fn another_tab_in_front_while_a_save_is_out_drops_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    e.ui.press("ctrl-tab");
    assert_eq!(showing(&e.ui), Showing::Chat);
    e.held.let_go();

    assert_eq!(e.saves_made(), 1);
    e.ui.frame();
    assert_eq!(e.saved(), numbered(3).replace("line 1\n", "line 1!\n"));
    assert_eq!((showing(&e.ui), where_it_is(&e.ui)), (Showing::Chat, at(PATH)));
}

/// Another workspace brought in front while the save is out drops the file asked for too, so coming back finds the
/// file that was typed in.
#[gpui_kit::test]
fn another_workspace_in_front_while_a_save_is_out_drops_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    let showing = e.ui.view().selected().cloned().unwrap();
    let workspace = |id: &WorkspaceId| SharedString::from(format!("workspace-{id}"));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    let other = e.other.clone();
    e.ui.click(workspace(&other));
    e.held.let_go();
    assert_eq!(e.saves_made(), 1);
    e.ui.click(workspace(&showing));

    e.ui.frame();
    assert_eq!(e.saved(), numbered(3).replace("line 1\n", "line 1!\n"));
    assert_eq!(where_it_is(&e.ui), at(PATH));
}

/// Going to another tab and back while the save is out drops the file asked for too, though the file tab is in front
/// again when the save is made.
#[gpui_kit::test]
fn another_tab_in_front_and_back_while_a_save_is_out_drops_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    e.ui.press("ctrl-tab");
    assert_eq!(showing(&e.ui), Showing::Chat);
    e.ui.click("show-file-tab");
    assert_eq!(showing(&e.ui), Showing::File);
    e.held.let_go();

    assert_eq!(e.saves_made(), 1);
    e.ui.frame();
    assert_eq!(where_it_is(&e.ui), at(PATH));
}

/// The save the file asked for waited for fails, which drops the file asked for, so discarding what was typed after
/// doesn't go there.
#[gpui_kit::test]
fn a_save_that_fails_while_another_file_is_asked_for_drops_it(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.texts.make_read_only(PATH);
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    e.held.let_go();
    e.ui.wait("the refusal", |ui| blocked_says(ui).is_some());
    e.ui.click("discard");

    e.ui.wait("nothing left to save", |ui| says(ui).is_none());
    assert_eq!(where_it_is(&e.ui), at(PATH));
}

/// Asking for the file that shows while a save is out drops the file asked for before.
#[gpui_kit::test]
fn asking_for_the_file_that_shows_while_a_save_is_out_drops_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    e.ui.click(SharedString::from(format!("all-file-{PATH}")));
    e.held.let_go();
    assert_eq!(e.saves_made(), 1);
    e.ui.frame();
    assert_eq!(where_it_is(&e.ui), at(PATH));
}

/// The agent changed the next line, so the hub refuses the save the file asked for waits on, and the file is read,
/// merged and saved again. The file asked for shows once that save is in, the agent's lines put in under what's typed
/// not dropping it. Where the agent changed the line typed in, the bar shows, and the file stays.
#[gpui_kit::test]
fn a_file_asked_for_waits_through_a_save_made_again_and_not_through_a_clash(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    for (agents, clash) in [("line 3\n", "three\n"), ("line 2\n", "line 2y\n")].into_iter().zip([false, true]) {
        let before = numbered(3);
        e.texts.write(PATH, &before);
        open(&mut e.ui, PATH, &before);
        e.type_at_the_end_of(2, "x");
        e.texts.write(PATH, &before.replace(agents.0, agents.1));
        e.held.hold();
        e.ui.press("secondary-s");
        e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
        WayOut::AnotherFile.take(&mut e.ui);
        e.held.let_go();

        if clash {
            e.ui.wait("the clash", |ui| blocked_says(ui).is_some());
            e.ui.frame();
            assert_eq!(where_it_is(&e.ui), at(PATH));
            continue;
        }
        e.ui.wait("the file asked for", |ui| where_it_is(ui) == at("src/lib.rs"));
        assert_eq!(e.saved(), before.replace("line 2\n", "line 2x\n").replace("line 3\n", "three\n"));
        assert_eq!(e.saves_made(), 2, "refused, then made again over the merge");
        show_all_files(&mut e.ui);
    }
}

/// Asking for another way out while a save is out replaces the one asked for before, so the tab goes only where it
/// was asked last.
#[gpui_kit::test]
fn asking_for_another_while_a_save_is_out_replaces_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    WayOut::ClosingTheTab.take(&mut e.ui);
    e.ui.frame();
    assert_eq!(where_it_is(&e.ui), at(PATH));
    e.held.let_go();

    e.ui.wait("the tab closed", |ui| where_it_is(ui) == WayOut::ClosingTheTab.to());
    assert_eq!(e.saves_made(), 1);
}

/// Typing again while the save is out drops the file asked for, so neither that save nor the next leaves.
#[gpui_kit::test]
fn typing_while_a_save_is_out_drops_the_file_asked_for(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(1, "!");
    e.held.hold();
    e.ui.press("secondary-s");
    e.ui.wait("the save on its way", |ui| says(ui) == Some("Saving…"));
    WayOut::AnotherFile.take(&mut e.ui);

    e.ui.click("file-lines");
    wait_for_the_keyboard_in_the_lines(&mut e.ui);
    e.type_at_the_end_of(2, "?");
    e.held.let_go();
    let texts = e.texts.clone();
    e.ui.wait("the first save", |_| texts.text(PATH).is_some_and(|text| text.contains("line 1!")));
    e.ui.press("secondary-s");

    e.wait_for_the_save(
        "the second save",
        &numbered(3).replace("line 1\n", "line 1!\n").replace("line 2\n", "line 2?\n"),
    );
    assert_eq!(where_it_is(&e.ui), at(PATH));
}

fn hold_search(e: &mut Editing<'_>) -> HeldList {
    let search = e.hub.wire().hold(|request| matches!(request, ClientRequest::TranscriptSearch(_)));
    drop(e.ui.view().hub().search_transcripts(Search { query: "plan".into(), scope: log::TranscriptScope::default() }));
    e.ui.wait("the search to reach the hub", |_| search.held() == 1);
    search
}

#[gpui_kit::test]
fn quitting_saves_whats_typed_with_a_search_still_blocked(cx: &mut TestAppContext) {
    let mut e = editing_six(cx, &numbered(3));
    let search = hold_search(&mut e);
    let save = e.hub.wire().hold(|request| matches!(request, ClientRequest::WorkspaceFilePatch(_)));
    let commands = e.ui.view().hub().commands();
    e.type_at_the_end_of(2, "x");

    choose(&mut e.ui, QUIT.0, QUIT.1);
    e.ui.wait("the file save to reach the hub", |_| save.held() == 1);
    assert_eq!(e.ui.view().quitting, Quitting::Waiting);
    assert_eq!(e.saved(), numbered(3));
    save.let_go();

    e.ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(search.held(), 1);
    assert!(commands.finished().try_recv().is_ok(), "Quit reached its deadline waiting for a search");
    e.ui.cx.update(App::shutdown);
}

/// A quit the system starts, from the Dock or at logout, comes without the menu, and saves what's typed as the menu's
/// does.
#[gpui_kit::test]
fn a_quit_without_the_menu_saves_whats_typed_with_a_search_still_blocked(cx: &mut TestAppContext) {
    let mut e = editing_six(cx, &numbered(3));
    let search = hold_search(&mut e);
    let commands = e.ui.view().hub().commands();
    e.type_at_the_end_of(2, "x");

    e.ui.cx.update(App::shutdown);

    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
    assert_eq!(search.held(), 1);
    assert!(commands.finished().try_recv().is_ok(), "the native quit hook timed out waiting for a search");
}

#[gpui_kit::test]
fn closing_the_window_saves_what_s_typed_first(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    e.type_at_the_end_of(2, "x");

    let closed = VisualTestContext::from_window(e.ui.handle, e.ui.cx).simulate_close();

    assert!(!closed, "it stays open while the save is on its way");
    e.ui.wait("quitting", |ui| ui.view().quitting == Quitting::Quit);
    assert_eq!(e.saved(), numbered(3).replace("line 2\n", "line 2x\n"));
    e.ui.cx.update(App::shutdown);
}

/// What can't be saved doesn't hold quitting up, and isn't asked about, which would leave quitting waiting.
#[gpui_kit::test]
fn quitting_with_a_save_that_failed_loses_it_without_asking(cx: &mut TestAppContext) {
    let (mut e, _) = refused(cx);

    e.ui.quit();

    assert_eq!((e.saves(), e.saved()), (1, numbered(3)));
}

#[gpui_kit::test]
fn switching_to_diff_keeps_the_editor_on_a_failed_save(cx: &mut TestAppContext) {
    let mut e = editing(cx, &numbered(3));
    assert!(!e.ui.has("show-workspace-diff"));
    e.summarized(&[(PATH, &numbered(3))]);
    e.ui.wait("a diff available", |ui| ui.has("show-workspace-diff"));
    e.texts.make_read_only(PATH);
    e.type_at_the_end_of(2, "x");
    e.ui.click("show-workspace-diff");
    e.ui.wait("the refusal", |ui| blocked_says(ui).is_some());
    assert_eq!(e.shown(), "line 1\nline 2x\nline 3\n");
    assert_eq!(where_it_is(&e.ui), at(PATH));
}
