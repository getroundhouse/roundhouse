//! An edit whose file has no diff to show, as one put back or one git ignores, opens the file at the edited line.

use std::num::NonZeroU32;

use code_view::CodeView;
use desktop::workspace_pane::WorkspacePane;
use desktop_scenes::support::chip;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, FileVersion, LineCounts, Observation, Observed, Rev,
};
use test_hub::TestHub;
use test_hub::events::text;

use super::inspecting::{CHANGE, PATH, chat, edit_at, replace_in};
use crate::all_files::{rendered, shown_text, viewer};
use crate::file_lines::{lines, wait_for_the_keyboard_in_the_lines};
use crate::support::{BASE_COMMIT, Ui};

#[gpui_kit::test]
fn a_reverted_edit_opens_the_file_at_its_line_with_no_switch(cx: &mut TestAppContext) {
    let (_hub, mut ui) = chat(cx, edit_at(2), "");
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the original file", |ui| shown_text(ui).as_deref() == Some("connection\n10\ndone\n"));
    assert!(!ui.has("show-workspace-diff"));
    assert!(!ui.has("file-ignored"));
    wait_for_the_keyboard_in_the_lines(&mut ui);
    assert_eq!(ui.cx.read_entity(&lines(&ui), CodeView::place), 1);
}

/// Git has no diff of a file it ignores, however much else the workspace changed, so the file opens, and only its mark
/// says why. Each read says it again, so the mark outlasts a save and follows what git says at a turn's end.
#[gpui_kit::test]
fn an_edit_to_a_file_git_ignores_opens_the_file_marked_as_ignored(cx: &mut TestAppContext) {
    const NOTES: &str = ".context/notes.txt";
    let (hub, mut ui) = chat(cx, replace_in(NOTES, 2, "10", "20"), CHANGE);
    let texts = hub.worker(&hub.workspaces()[0].id).worktree_texts();
    hub.update_all_files(|files| {
        files.worktree_texts.write(NOTES, "timeout\n20\n");
        files.ignored_files.insert(NOTES.into());
    });
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the file, marked", |ui| shown_text(ui).as_deref() == Some("timeout\n20\n") && ui.has("file-ignored"));
    assert!(!ui.has("show-workspace-diff"));
    ui.hover("file-ignored");
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("tooltip-words").as_deref(), Some("Ignored by Git"));
    assert!(ui.bounds("file-ignored").right() <= ui.bounds("file-path").left(), "nothing between the name and copy");

    wait_for_the_keyboard_in_the_lines(&mut ui);
    ui.paste_text("x");
    ui.press("secondary-s");
    ui.wait("the save", |_| texts.text(NOTES).as_deref() == Some("timeout\nx20\n"));
    ui.wait_for_commands();
    assert!(ui.has("file-ignored"), "after a save");

    hub.update_all_files(|files| files.worktree_texts.write(NOTES, "timeout\nx20\nmore\n"));
    read_again(&mut ui);
    ui.wait("what the agent wrote", |ui| shown_text(ui).as_deref() == Some("timeout\nx20\nmore\n"));
    assert!(ui.has("file-ignored"), "after a turn");

    hub.update_all_files(|files| {
        files.worktree_texts.write(NOTES, "timeout\n");
        files.ignored_files.clear();
    });
    read_again(&mut ui);
    ui.wait("the file git no longer ignores", |ui| shown_text(ui).as_deref() == Some("timeout\n"));
    assert!(!ui.has("file-ignored"));
}

/// Added to git by force, the file is the same bytes, so nothing reads it again to hear that git ignores it no more.
#[gpui_kit::test]
fn a_file_the_changes_come_to_list_is_no_longer_marked_as_ignored(cx: &mut TestAppContext) {
    const NOTES: &str = ".context/notes.txt";
    let (hub, mut ui) = chat(cx, replace_in(NOTES, 2, "10", "20"), "");
    hub.update_all_files(|files| {
        files.worktree_texts.write(NOTES, "timeout\n20\n");
        files.ignored_files.insert(NOTES.into());
    });
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the file, marked", |ui| shown_text(ui).is_some() && ui.has("file-ignored"));

    let added = ChangedFile {
        path: NOTES.into(),
        from: None,
        status: ChangeStatus::Added,
        lines: Some(LineCounts { added: 2, removed: 0 }),
        version: Some(FileVersion::of(b"timeout\n20\n")),
        name_not_utf8: false,
    };
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: hub.workspaces()[0].id.clone(),
        changes: Observed::Current { value: ChangeSummary::new(CommitId::from(BASE_COMMIT), vec![added]) },
        rev: Rev::default(),
    });
    ui.wait("the switch to its diff", |ui| ui.has("show-workspace-diff"));
    assert!(!ui.has("file-ignored"));
}

/// As at a turn's end.
fn read_again(ui: &mut Ui<'_>) {
    let pane = ui.pane().unwrap();
    pane.update(ui.cx, WorkspacePane::shown);
    ui.frame();
}

/// The edit's line would turn the file to its source.
#[gpui_kit::test]
fn a_reverted_edit_to_a_markdown_file_opens_it_rendered(cx: &mut TestAppContext) {
    let (hub, mut ui) = chat(cx, replace_in("notes.md", 3, "10", "20"), "");
    hub.update_all_files(|files| files.worktree_texts.write("notes.md", "# Notes\n\nThe timeout is 10.\n"));
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the file, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe timeout is 10."));
}

/// Its rendering is of the file as the edit left it, though the file was open since before, and no turn has ended.
#[gpui_kit::test]
fn a_reverted_edit_to_a_markdown_file_open_since_before_it_renders_what_the_file_holds_now(cx: &mut TestAppContext) {
    const LINKED: &str = "/workspaces/ledger/notes.md";
    let mut did = vec![text("msg-1", &format!("[notes]({LINKED})"))];
    did.extend(replace_in("notes.md", 3, "10", "20"));
    let (hub, mut ui) = chat(cx, did, "");
    hub.update_all_files(|files| files.worktree_texts.write("notes.md", "# Notes\n\nThe timeout is 10.\n"));
    ui.wait("the reply's link", |ui| ui.has(chip(LINKED)));
    ui.click(chip(LINKED));
    ui.wait("the file as it was", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe timeout is 10."));
    let chat = ui.active_chat();
    ui.show_chat(&chat);
    hub.update_all_files(|files| files.worktree_texts.write("notes.md", "# Notes\n\nThe timeout is 20.\n"));
    click_the_edit_with_the_chat_in_front_again(&mut ui);
    ui.wait("the file as it is", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe timeout is 20."));
}

fn click_the_edit_with_the_chat_in_front_again(ui: &mut Ui<'_>) {
    let chat = ui.active_chat();
    ui.show_chat(&chat);
    ui.wait("the edit's filename", |ui| !ui.shown("call-file/").is_empty());
    let edited = ui.shown("call-file/").remove(0);
    ui.click(edited);
}

/// The file was already open at a line a link named, and the tab has no other file to load. Read anew for the edit's
/// line, it's found as it shows, so its lines stay, with what can be undone in them. The read after that one lands
/// only once it has.
#[gpui_kit::test]
fn a_reverted_edit_shows_its_line_in_place_of_one_a_link_left(cx: &mut TestAppContext) {
    const LINKED: &str = "/workspaces/ledger/client.txt";
    let mut did = vec![text("msg-1", &format!("[client]({LINKED}:3)"))];
    did.extend(edit_at(2));
    let (hub, mut ui) = chat(cx, did, "");
    ui.wait("the reply's link", |ui| ui.has(chip(LINKED)));
    ui.click(chip(LINKED));
    ui.wait("the linked line", |ui| ui.has("file-lines") && ui.cx.read_entity(&lines(ui), CodeView::place) == 2);
    let shown = lines(&ui).entity_id();
    click_the_edit_with_the_chat_in_front_again(&mut ui);
    ui.wait("the edited line", |ui| ui.cx.read_entity(&lines(ui), CodeView::place) == 1);

    hub.update_all_files(|files| files.worktree_texts.write(PATH, "connection\n10\ndone\nmore\n"));
    read_again(&mut ui);
    ui.wait("what was written since", |ui| shown_text(ui).as_deref() == Some("connection\n10\ndone\nmore\n"));
    assert_eq!(lines(&ui).entity_id(), shown);
}

/// Opens the file from a link, leaves it behind the chat, and has the agent write three lines above the one it edits.
fn written_to_behind_the_chat(cx: &mut TestAppContext) -> (TestHub, Ui<'_>) {
    const LINKED: &str = "/workspaces/ledger/client.txt";
    let mut did = vec![text("msg-1", &format!("[client]({LINKED})"))];
    did.extend(edit_at(5));
    let (hub, mut ui) = chat(cx, did, "");
    ui.wait("the reply's link", |ui| ui.has(chip(LINKED)));
    ui.click(chip(LINKED));
    ui.wait("the file as it was", |ui| shown_text(ui).as_deref() == Some("connection\n10\ndone\n"));
    let chat = ui.active_chat();
    ui.show_chat(&chat);
    hub.update_all_files(|files| files.worktree_texts.write(PATH, WRITTEN_TO));
    (hub, ui)
}

const WRITTEN_TO: &str = "one\ntwo\nthree\nconnection\n20\ndone\n";

fn shows_the_edited_line_of_what_s_there_now(ui: &mut Ui<'_>) {
    click_the_edit_with_the_chat_in_front_again(ui);
    ui.wait("what the file holds now", |ui| shown_text(ui).as_deref() == Some(WRITTEN_TO));
    ui.wait("the edited line", |ui| ui.cx.read_entity(&lines(ui), CodeView::place) == 4);
    ui.frame();
    assert_eq!(ui.cx.read_entity(&lines(ui), |lines, _| lines.marked()), Some(4..5));
}

/// The line is the file's as the edit left it, which what was read before the edit doesn't have there.
#[gpui_kit::test]
fn an_edit_to_a_file_open_since_before_it_shows_its_line_in_what_the_file_holds_now(cx: &mut TestAppContext) {
    let (_hub, mut ui) = written_to_behind_the_chat(cx);
    read_again(&mut ui);
    shows_the_edited_line_of_what_s_there_now(&mut ui);
}

/// No summary lists a file git ignores, or one put back, so only the click says the file may have changed.
#[gpui_kit::test]
fn an_edit_clicked_before_its_turn_ends_shows_its_line_in_what_the_file_holds_now(cx: &mut TestAppContext) {
    let (_hub, mut ui) = written_to_behind_the_chat(cx);
    shows_the_edited_line_of_what_s_there_now(&mut ui);
}

/// Read anew for a line, the file takes the place of the lines only while nothing is typed in them. What's typed as
/// the read is out takes it in later, as any other time.
#[gpui_kit::test]
fn what_s_typed_while_the_file_is_read_for_a_line_stays(cx: &mut TestAppContext) {
    let (_hub, mut ui) = written_to_behind_the_chat(cx);
    ui.click("show-file-tab");
    wait_for_the_keyboard_in_the_lines(&mut ui);
    assert_eq!(shown_text(&ui).as_deref(), Some("connection\n10\ndone\n"), "nothing has read the file since");

    let line = NonZeroU32::new(5).unwrap();
    ui.cx.update_entity(&viewer(&ui), |viewer, cx| viewer.show_linked_lines(line..=line, cx));
    // Before anything else runs, so before the read lands.
    ui.cx.update_window(ui.handle, |_, window, cx| window.between_frames().type_character('x', cx)).unwrap();
    ui.frame();
    assert_eq!(shown_text(&ui).as_deref(), Some("connection\n10\ndone\nx"));
    read_again(&mut ui);
    ui.wait("what the agent wrote, under what's typed", |ui| {
        shown_text(ui).as_deref() == Some("one\ntwo\nthree\nconnection\n20\ndone\nx")
    });
}

/// The link's line had turned the file to its source, which the edit's line would too.
#[gpui_kit::test]
fn a_reverted_edit_to_a_markdown_file_a_link_left_as_source_opens_it_rendered(cx: &mut TestAppContext) {
    const LINKED: &str = "/workspaces/ledger/notes.md";
    let mut did = vec![text("msg-1", &format!("[notes]({LINKED}:1)"))];
    did.extend(replace_in("notes.md", 3, "10", "20"));
    let (hub, mut ui) = chat(cx, did, "");
    hub.update_all_files(|files| files.worktree_texts.write("notes.md", "# Notes\n\nThe timeout is 10.\n"));
    ui.wait("the reply's link", |ui| ui.has(chip(LINKED)));
    ui.click(chip(LINKED));
    ui.wait("the linked line's source", |ui| ui.has("file-lines"));
    click_the_edit_with_the_chat_in_front_again(&mut ui);
    ui.wait("the file, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nThe timeout is 10."));
}
