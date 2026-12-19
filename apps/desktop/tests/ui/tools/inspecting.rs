//! A call keeps what happened at that step. Its filename opens what's in the workspace now.

use gpui_kit::{AppContext as _, TestAppContext, px, size};
use protocol::capability::calls::call::{FilePatch, Patch, PatchChange, Search, Shows};
use protocol::capability::calls::output::{Found, FoundLine};
use protocol::capability::calls::{Call, CallOutput};
use protocol::event::{EventBody, FileChange, Hunk, HunkLine, LineMark};
use protocol::model::{CommitId, FileContents, GitDiff, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{changed, edit, failed, finished_turn, first_turn, typed_call, updated, user_prompt};

use crate::all_files::shown_text;
use crate::file_lines::{lines, wait_for_the_keyboard_in_the_lines};
use crate::support::{BASE_COMMIT, Ui, one_chat, open_on_the_chat};

const PATH: &str = "client.txt";
const CHANGE: &str = "diff --git a/client.txt b/client.txt
--- a/client.txt
+++ b/client.txt
@@ -1,3 +1,3 @@
 connection
-10
+30
 done
";

fn chat<'a>(cx: &'a mut TestAppContext, did: Vec<EventBody>, patch: &str) -> (TestHub, Ui<'a>) {
    let mut events = first_turn(user_prompt("Increase the timeout."), []);
    events.extend(did);
    events.push(finished_turn(12, 0.04));
    let (hub, chat) = one_chat(SessionStatus::Idle, events);
    let workspace = &hub.workspaces()[0].id;
    hub.set_diff(
        workspace,
        GitDiff { base_commit: CommitId::from(BASE_COMMIT), patch: patch.into(), truncated: false },
    );
    let timeout = if patch.is_empty() { 10 } else { 30 };
    hub.update_all_files(|files| files.worktree_texts.write(PATH, &format!("connection\n{timeout}\ndone\n")));
    let ui = open_on_the_chat(cx, &hub, &chat);
    (hub, ui)
}

fn edit_at(line: u32) -> Vec<EventBody> {
    replace(line, "10", "20")
}

fn replace(line: u32, before: &str, after: &str) -> Vec<EventBody> {
    let lines = vec![
        HunkLine { mark: LineMark::Removed, text: before.into() },
        HunkLine { mark: LineMark::Added, text: after.into() },
    ];
    let hunks = vec![Hunk { old_start: line, new_start: line, lines }];
    vec![edit("first", "edit", PATH, before, after), changed("edit", PATH, FileChange::Changed { hunks })]
}

#[gpui_kit::test]
fn an_edit_opens_in_the_chat_but_its_filename_opens_the_workspace_diff(cx: &mut TestAppContext) {
    let (_hub, mut ui) = chat(cx, edit_at(2), CHANGE);
    ui.click("toggle-sidebar");
    ui.click("toggle-diff");
    ui.cx.simulate_window_resize(ui.handle, size(px(620.0), px(800.0)));
    ui.frame();
    let chip = ui.shown("call-file/").remove(0);
    ui.hover(chip.clone());
    ui.wait_out_a_tooltip();
    let filename = ui.bounds(chip.clone());
    let preview = ui.bounds("edit-preview");
    assert_eq!(preview.left(), filename.left(), "even when the title and filename share a compact row");
    assert!((filename.top() - preview.bottom() - px(8.0)).abs() < px(1.0));
    ui.click_labelled("Edit", 0);
    ui.hover(chip.clone());
    ui.wait_out_a_tooltip();
    assert!(!ui.visible("edit-preview"));
    ui.click_label("Copy added lines");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("20"));

    ui.click(chip);
    ui.wait("the workspace diff", |ui| ui.has("diff-lines"));
    let diff = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.diff.as_ref().unwrap().file.clone());
    ui.wait("the later change", |ui| ui.cx.read_entity(&diff, |d, _| d.shows_line(2)).as_deref() == Some("30"));
    ui.click("show-current-file");
    ui.wait("the current file", |ui| shown_text(ui).as_deref() == Some("connection\n30\ndone\n"));
    wait_for_the_keyboard_in_the_lines(&mut ui);
    let editor = lines(&ui);
    assert_eq!(ui.cx.read_entity(&editor, code_view::CodeView::place), 1);
    ui.press("right");
    ui.click("show-workspace-diff");
    ui.wait("back to diff", |ui| ui.has("diff-lines"));
    ui.click("show-current-file");
    wait_for_the_keyboard_in_the_lines(&mut ui);
    assert_eq!(lines(&ui), editor);
    ui.paste_text("x");
    ui.wait("the same caret", |ui| shown_text(ui).as_deref() == Some("connection\n3x0\ndone\n"));
    ui.press("secondary-w");
    ui.wait("back in the chat", |ui| !ui.labelled("Edit").is_empty());
    assert_eq!(ui.labelled("Edit")[0].expanded(), Some(true));
}

#[gpui_kit::test]
fn an_undone_edit_reveals_its_line_in_the_remaining_diff(cx: &mut TestAppContext) {
    let (hub, mut ui) = chat(cx, edit_at(50), CHANGE);
    let base = format!("connection\n10\ndone\n{}10\n", "unchanged\n".repeat(46));
    let current = base.replacen("10", "30", 1);
    hub.set_base_file(PATH, FileContents::Text { text: base, version: None });
    hub.update_all_files(|files| files.worktree_texts.write(PATH, &current));
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the workspace diff", |ui| ui.has("diff-lines"));
    let diff = ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.diff.as_ref().unwrap().file.clone());
    ui.wait("the completed diff", |ui| ui.cx.read_entity(&diff, |d, _| d.is_ready()));
    ui.cx.read_entity(&diff, |d, _| {
        assert_eq!(d.shows_line(2).as_deref(), Some("30"));
        assert_eq!(d.shows_line(50).as_deref(), Some("10"));
        assert!(d.shows_line(25).is_none(), "the rest stays folded");
    });
    ui.click("show-current-file");
    ui.wait("the current file", |ui| shown_text(ui).as_deref() == Some(current.as_str()));
    wait_for_the_keyboard_in_the_lines(&mut ui);
    let editor = lines(&ui);
    assert_eq!(ui.cx.read_entity(&editor, code_view::CodeView::place), 49);
}

#[gpui_kit::test]
fn a_reverted_edit_explains_why_it_opens_the_file(cx: &mut TestAppContext) {
    let (_hub, mut ui) = chat(cx, edit_at(2), "");
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the original file", |ui| shown_text(ui).as_deref() == Some("connection\n10\ndone\n"));
    assert!(ui.has("no-workspace-diff"));
    assert!(!ui.has("show-workspace-diff"));
}

#[gpui_kit::test]
fn a_failed_edit_opens_the_file_even_when_there_are_changes(cx: &mut TestAppContext) {
    let did = vec![edit("first", "attempt", PATH, "10", "20"), failed("attempt", "Missing text")];
    let (_hub, mut ui) = chat(cx, did, CHANGE);
    let chip = ui.shown("call-file/").remove(0);
    ui.hover(chip.clone());
    ui.wait_out_a_tooltip();
    assert!(!ui.visible("edit-preview"));
    ui.click(chip);
    ui.wait("the file", |ui| ui.has("file-lines"));
    assert!(ui.has("show-workspace-diff"));
    assert!(!ui.has("no-workspace-diff"));
}

#[gpui_kit::test]
fn each_path_in_a_patch_opens_its_diff_and_a_deleted_file_has_no_switch(cx: &mut TestAppContext) {
    let files = vec![
        FilePatch {
            path: "old.txt".into(),
            change: PatchChange::Update { move_to: Some(PATH.into()), hunks: Vec::new() },
        },
        FilePatch { path: "gone.txt".into(), change: PatchChange::Delete },
    ];
    let did = vec![typed_call("first", "patch", Call::Patch(Patch { files })), updated("patch", PATH)];
    let patch = format!(
        "{CHANGE}diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n"
    );
    let (_hub, mut ui) = chat(cx, did, &patch);
    ui.click_labelled("Edit 2 files", 0);
    let moved = ui.shown("found-path-0/").remove(0);
    ui.click(moved);
    ui.wait("the new path", |ui| ui.has("diff-lines"));
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.file_tab()).as_deref(), Some(PATH));
    ui.press("secondary-w");
    ui.wait("the open patch", |ui| !ui.shown("found-path-1/").is_empty());
    let gone = ui.shown("found-path-1/").remove(0);
    ui.click(gone);
    ui.wait("the removed file", |ui| ui.has("diff-lines"));
    assert!(ui.has("diff-split"));
    assert!(!ui.has("show-current-file"));
    assert!(!ui.has("diff-whole-file"));
}

#[gpui_kit::test]
fn dragging_across_an_open_edit_copies_the_code_without_line_numbers(cx: &mut TestAppContext) {
    let did = replace(2, "\t    café", "    \tthé\t20");
    let (_hub, mut ui) = chat(cx, did, CHANGE);
    ui.click_labelled("Edit", 0);
    let id = ui.shown("file/").remove(0);
    let area = ui.bounds(id);
    let inside = gpui_kit::point(px(14.0), px(12.0));
    ui.drag(area.origin + inside, area.bottom_right() - inside);
    ui.press("secondary-c");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("\t    café\n    \tthé\t20"));
}

#[gpui_kit::test]
fn a_write_saves_the_current_file_before_switching_back_to_diff(cx: &mut TestAppContext) {
    let did = vec![test_hub::events::write("first", "write", PATH, "20"), updated("write", PATH)];
    let (_hub, mut ui) = chat(cx, did, CHANGE);
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the diff", |ui| ui.has("diff-lines"));
    ui.click("show-current-file");
    ui.wait("the editor", |ui| ui.has("file-lines"));
    wait_for_the_keyboard_in_the_lines(&mut ui);
    ui.paste_text("new ");
    ui.click("show-workspace-diff");
    ui.wait("the save and the diff", |ui| ui.has("diff-lines"));
    ui.press("secondary-w");
    ui.wait("the chat", |ui| !ui.shown("call-file/").is_empty());
    let chip = ui.shown("call-file/").remove(0);
    ui.click(chip);
    ui.wait("the diff again", |ui| ui.has("diff-lines"));
    ui.click("show-current-file");
    ui.wait("the saved file read again", |ui| shown_text(ui).as_deref() == Some("new connection\n30\ndone\n"));
}

#[gpui_kit::test]
fn a_search_match_opens_the_current_line_even_when_the_file_changed(cx: &mut TestAppContext) {
    let search = Search { pattern: "30".into(), path: None, files: None, shows: Shows::Lines };
    let matches = vec![FoundLine { path: PATH.into(), line: 2, text: "30".into() }];
    let found = CallOutput::Found(Found::Lines { lines: matches, truncated: false });
    let did = vec![
        typed_call("first", "search", Call::Search(search)),
        test_hub::events::typed_result("search", found, false),
    ];
    let (_hub, mut ui) = chat(cx, did, CHANGE);
    let row = ui.shown("call/").remove(0);
    ui.click(row);
    let heading = ui.shown("found-path-0/").remove(0);
    ui.click(heading);
    ui.wait("the file", |ui| ui.has("file-lines"));
    assert_eq!(ui.cx.read_entity(&lines(&ui), code_view::CodeView::place), 1);
}
