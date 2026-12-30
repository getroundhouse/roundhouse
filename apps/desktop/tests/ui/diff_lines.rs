//! The app decides how the window shows a diff, so these open on a fake hub holding a made-up diff and base.

#![cfg(test)]

use desktop::file_comments::Comments;
use desktop::file_diff::{DiffView, FileDiff};
use desktop::shared_choice::OnASwitch as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::comparison::DiffRange;
use protocol::model::{CommitId, DiffSide, FileContents, FileDiffBody, GitDiff, WorkspaceId};
use protocol::worker::{Compare, CompareFile};
use test_hub::{TestHub, Turn, WorkerAnswer};

use crate::support::{Diff, Ui};

/// A change to line 30 of `long.txt`, 40 lines long, with three lines either side, one that adds `other.txt`, and one
/// that adds a line to `a.txt`.
pub(crate) const PATCH: &str = "diff --git a/a.txt b/a.txt
index 5626abf..814f4a4 100644
--- a/a.txt
+++ b/a.txt
@@ -1 +1,2 @@
 one
+two
diff --git a/long.txt b/long.txt
index 1f2e3d4..5c6b7a8 100644
--- a/long.txt
+++ b/long.txt
@@ -27,7 +27,7 @@
 line 27
 line 28
 line 29
-line 30
+line thirty
 line 31
 line 32
 line 33
diff --git a/other.txt b/other.txt
new file mode 100644
index 0000000..9d8c7b6
--- /dev/null
+++ b/other.txt
@@ -0,0 +1 @@
+other
";

/// Opens on a hub whose workspaces' diffs are `patch`, with one of two workspaces showing.
pub(crate) fn changed_on_a_hub<'a>(
    cx: &'a mut TestAppContext,
    patch: &str,
    base: &[(&str, String)],
) -> (TestHub, Ui<'a>, Diff, WorkspaceId) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspaces = ["ledger", "points"].map(|name| hub.workspace(&project, name));
    let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
    for workspace in &workspaces {
        hub.chat(workspace, Turn::Idle, Vec::new());
        let diff = GitDiff { base_commit: base_commit.clone(), patch: patch.to_string(), truncated: false };
        hub.set_diff(workspace, diff);
    }
    for (path, text) in base {
        hub.set_base_file(*path, FileContents::Text { text: text.clone(), version: None });
    }
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    let diff = ui.open_changes();
    (hub, ui, diff, other)
}

fn a_long_file_on_a_hub(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Diff, WorkspaceId) {
    let long = Vec::from_fn(40, |n| format!("line {}\n", n + 1)).concat();
    let (hub, mut ui, diff, other) = changed_on_a_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".to_string())]);
    ui.open_diff_of(&diff, "long.txt");
    (hub, ui, diff, other)
}

fn up_at_the_top() -> ElementId {
    ("fold-up", 1_usize).into()
}

pub(crate) fn down_at_the_end() -> ElementId {
    ("fold-down", 34_usize).into()
}

fn shown_as(ui: &Ui<'_>, diff: &Diff) -> DiffView {
    ui.cx.read_entity(&diff.file, FileDiff::shown_as)
}

#[gpui_kit::test]
fn the_lines_git_left_out_open_from_the_change_a_step_at_a_time(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_hub(cx);
    assert!(ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()), "the file as it was fills in the folds");
    assert!(ui.has(up_at_the_top()) && ui.has(down_at_the_end()));

    ui.click(up_at_the_top());

    assert!(ui.has(up_at_the_top()), "twenty of the 26 lines above the change show, and the rest stay folded");
    ui.click(up_at_the_top());
    assert!(!ui.has(up_at_the_top()), "and the rest show the next time");
    ui.click(down_at_the_end());
    assert!(!ui.has(down_at_the_end()), "the seven below show at once, as there are fewer than twenty");
}

/// A fold is a line tall, and its arrows, small buttons, reach a little past it, over the lines either side.
#[gpui_kit::test]
fn a_fold_s_arrows_reach_past_it_but_not_over_a_line_s_add_button_or_out_of_the_view(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_hub(cx);
    ui.click("diff-unified");
    let (lines, up) = (ui.bounds("diff-lines"), ui.bounds(up_at_the_top()));
    assert!(up.top() >= lines.top(), "the top fold's arrow is whole: {up:?} in {lines:?}");

    ui.click_at(point(up.center().x, up.top() + px(1.0)));
    let shown = |ui: &Ui<'_>, line: u32| ui.cx.read_entity(&diff.file, |f, _| f.shows_line(line));
    assert_eq!(shown(&ui, 7).as_deref(), Some("line 7"), "a click at its top edge opens it");

    // Side by side, where the numbers' column is only as wide as two arrows, and the old side's numbers are under
    // the fold's.
    ui.click("diff-split");
    let add = ui.add_button(0, "new", 33);
    let down = ui.bounds(down_at_the_end());
    let both = down.intersect(&add);
    assert!(
        both.size.height > px(0.0) && both.size.width > px(0.0),
        "the arrow below line 33 reaches it: {down:?} {add:?}"
    );
    // At its left, since a click lets go a pixel to the right of where it pressed.
    ui.click_at(point(both.left() + px(0.25), both.center().y));
    let writing = ui.cx.read_entity(&diff.comments, Comments::writing).map(|draft| (draft.side, draft.line));
    assert_eq!(writing, Some((DiffSide::New, 33)), "the line's add button has the click");
    assert!(ui.has(down_at_the_end()), "and the fold stays shut");
}

#[gpui_kit::test]
fn what_was_opened_stays_open_while_another_file_shows_and_folds_once_the_tab_closes(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_hub(cx);
    ui.click(down_at_the_end());

    ui.open_diff_of(&diff, "other.txt");
    ui.open_diff_of(&diff, "long.txt");
    assert!(!ui.has(down_at_the_end()), "the lines opened below the change are still open");
    ui.press("secondary-w");
    ui.open_diff_of(&diff, "long.txt");

    assert!(ui.has(down_at_the_end()), "and fold again once the tab has closed");
}

#[gpui_kit::test]
fn the_view_chosen_shows_in_every_workspace(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, second) = a_long_file_on_a_hub(cx);
    assert_eq!(shown_as(&ui, &diff), DiffView::Unified);

    ui.click(DiffView::Split.id());
    assert_eq!(shown_as(&ui, &diff), DiffView::Split);
    assert!(ui.has(up_at_the_top()), "side by side folds as one column does");
    ui.click("diff-whole-file");
    assert_eq!(shown_as(&ui, &diff), DiffView::Split);
    assert!(!ui.has(up_at_the_top()), "nothing folds in the whole file");

    ui.click("diff-unified");
    assert!(!ui.has(up_at_the_top()), "changing columns keeps unchanged lines visible");
    ui.click("diff-whole-file");
    assert!(ui.has(up_at_the_top()), "the second click folds them again");
    ui.click("diff-split");
    ui.click(SharedString::from(format!("workspace-{second}")));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&second) && ui.pane().is_some());
    let other = ui.open_changes();
    ui.open_diff_of(&other, "a.txt");
    assert_eq!(shown_as(&ui, &other), DiffView::Split, "a workspace opened since shows it too");
}

#[gpui_kit::test]
fn lines_dragged_across_are_copied_as_the_file_has_them(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, _) = a_long_file_on_a_hub(cx);
    // In its numbers, since its button to add a comment is over the start of its code.
    let start = |ui: &mut Ui<'_>, line: u32| {
        ui.frame();
        let id = ElementId::Name(format!("add-comment-new-{line}").into());
        let button = ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap();
        point(button.left() - px(4.0), button.center().y)
    };
    let (from, to) = (start(&mut ui, 28), start(&mut ui, 31) + point(px(400.0), px(0.0)));

    ui.drag(from, to);
    ui.press("secondary-c");

    let copied = "line 28\nline 29\nline 30\nline thirty\nline 31";
    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::selected_text).as_deref(), Some(copied), "the line removed too");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(copied));

    let held = hub.hold_worker().of::<Compare>();
    let range = DiffRange { base: "main".into(), tip: Some("a".repeat(40).into()) };
    ui.cx.update_entity(&diff.review, |review, cx| review.compare(Some(range), cx));
    ui.wait("the new comparison", |_| held.runs() > 0);
    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::selected_text), None);
}

#[gpui_kit::test]
fn a_long_line_wraps_until_wrap_lines_is_unticked_and_then_scrolls_sideways_under_its_numbers(cx: &mut TestAppContext) {
    // Far wider than the diff, by more than the most it's scrolled. A longer line would only cost time to lay out.
    let long = "long ".repeat(60);
    let added = |file: &str| {
        format!(
            "diff --git a/{file} b/{file}\nnew file mode 100644\nindex 0000000..4b5c6d7\n--- /dev/null\n+++ b/{file}\n\
             @@ -0,0 +1,2 @@\n+short\n+{long}\n"
        )
    };
    let patch = [added("also-wide.txt"), added("wide.txt")].concat();
    let (_hub, mut ui, diff, _) = changed_on_a_hub(cx, &patch, &[]);
    ui.open_diff_of(&diff, "wide.txt");
    let across = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::scrolled_across);
    let button = |ui: &mut Ui<'_>| {
        ui.frame();
        let id = ElementId::Name("add-comment-new-1".into());
        ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap()
    };
    let numbers = button(&mut ui);

    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.0), px(0.0))));
    assert_eq!(across(&ui), px(0.0), "wrapped, no line is past the edge");

    ui.switch_wrap_lines();
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.0), px(0.0))));

    assert_eq!(across(&ui), px(120.0));
    assert_eq!(button(&mut ui), numbers, "the line numbers, and what's over them, stay where they are");
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(500.0), px(0.0))));
    assert_eq!(across(&ui), px(0.0), "and it goes back no further than the start");
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.0), px(0.0))));
    ui.open_diff_of(&diff, "also-wide.txt");
    assert_eq!(across(&ui), px(0.0), "another file starts at the start of its lines");
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.0), px(0.0))));
    assert_eq!(across(&ui), px(120.0), "and its long lines run on too, as every file's do");

    ui.switch_wrap_lines();
    assert_eq!(across(&ui), px(0.0), "ticked again, they wrap");
}

const MARKDOWN: &str = "diff --git a/notes.md b/notes.md
index 1a2b3c4..5d6e7f8 100644
--- a/notes.md
+++ b/notes.md
@@ -1,5 +1,5 @@
 # Notes
 
-One.
+One, changed.
 
 The end.
diff --git a/new.md b/new.md
new file mode 100644
index 0000000..9d8c7b6
--- /dev/null
+++ b/new.md
@@ -0,0 +1 @@
+[A new file.](notes.md)
";

#[gpui_kit::test]
fn a_committed_diff_keeps_workspace_comments_and_edits_out_of_its_lines_and_rendered_document(cx: &mut TestAppContext) {
    let notes = "# Notes\n\nOne.\n\nThe end.\n".to_string();
    let (hub, mut ui, diff, _) = changed_on_a_hub(cx, MARKDOWN, &[("notes.md", notes)]);
    hub.on_worker_request(|request: &CompareFile| {
        let patch = "diff --git a/notes.md b/notes.md\n--- a/notes.md\n+++ b/notes.md\n\
                     @@ -3 +3 @@\n-One.\n+[Committed.](new.md:1)\n";
        Some(WorkerAnswer::Now(Ok(protocol::model::FileDiff {
            base_commit: request.file.base.clone(),
            version: None,
            body: FileDiffBody::Patch { patch: patch.into(), next_line: None },
        })))
    });
    ui.open_diff_of(&diff, "notes.md");
    ui.click("add-comment-new-3");
    ui.input("Check the edit");
    ui.wait("the workspace draft", |ui| ui.has("comment-draft"));
    let held = hub.hold_worker().of::<Compare>();
    let range = DiffRange { base: "main".into(), tip: Some("a".repeat(40).into()) };

    ui.cx.update_entity(&diff.review, |review, cx| review.compare(Some(range), cx));
    ui.wait("the requested comparison", |_| held.runs() > 0);
    assert!(!ui.has("diff-lines") && !ui.has("show-current-file") && !ui.has("comment-draft"));
    held.release();

    ui.wait("the committed lines", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| {
            f.shows_lines(cx) && f.shows_line(3).as_deref() == Some("[Committed.](new.md:1)")
        })
    });
    assert!(!ui.has("show-current-file") && !ui.has("add-comment-new-3") && !ui.has("comment-draft"));
    ui.click(DiffView::Rendered.id());
    ui.wait("the committed changes rendered with their unchanged lines", |ui| {
        ui.cx.read_entity(&diff.file, FileDiff::rendered).as_deref() == Some("Notes\n\nOne.\n\nCommitted.\n\nThe end.")
    });
    crate::file_links::click_words(&mut ui, "Committed.");
    assert_eq!(ui.cx.opened_url(), None);
    assert_eq!(ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.file_tab()).as_deref(), Some("notes.md"));

    ui.cx.update_entity(&diff.review, |review, cx| review.compare(None, cx));
    ui.wait("the workspace changes rendered again", |ui| {
        ui.cx.read_entity(&diff.file, FileDiff::rendered).as_deref()
            == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end.")
    });
    ui.click(DiffView::Unified.id());
    ui.wait("the worktree controls and draft", |ui| ui.has("show-current-file") && ui.has("comment-draft"));
    assert_eq!(ui.cx.read_entity(&diff.comments, Comments::writing).unwrap().text, "Check the edit");
}

#[gpui_kit::test]
fn a_markdown_file_s_diff_shows_rendered_and_another_file_its_lines(cx: &mut TestAppContext) {
    let notes = "# Notes\n\nOne.\n\nThe end.\n".to_string();
    let (_hub, mut ui, diff, _) =
        changed_on_a_hub(cx, &format!("{MARKDOWN}{PATCH}"), &[("notes.md", notes), ("a.txt", "one\n".into())]);
    let rendered = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::rendered);
    ui.open_diff_of(&diff, "notes.md");
    ui.click(DiffView::Rendered.id());
    ui.wait("the diff, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end."));
    assert!(!ui.has("diff-whole-file"), "nothing is folded, so there's nothing to show or collapse");

    ui.open_diff_of(&diff, "new.md");
    ui.wait("the file it adds, rendered", |ui| rendered(ui).as_deref() == Some("A new file."));

    crate::file_links::click_words(&mut ui, "A new file.");
    ui.wait("the link in the diff opened the worktree file", |ui| {
        ui.cx.read_entity(&ui.pane().unwrap(), |pane, _| pane.file_tab()).as_deref() == Some("notes.md")
    });
    assert_eq!(ui.cx.opened_url(), None);

    ui.open_diff_of(&diff, "notes.md");
    ui.wait("the modified file opened in Rendered", |ui| {
        rendered(ui).as_deref() == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end.")
    });
    ui.click(DiffView::Unified.id());
    ui.wait("unified sides built after leaving Rendered", |ui| {
        ui.cx.read_entity(&diff.file, |file, _| {
            file.is_ready() && file.shows_line(3).as_deref() == Some("One, changed.")
        })
    });
    ui.click(DiffView::Rendered.id());

    ui.open_diff_of(&diff, "a.txt");
    ui.wait("a file that isn't Markdown", |ui| ui.cx.read_entity(&diff.file, |file, _| file.shows_line(2).is_some()));
    assert!(!ui.has(DiffView::Rendered.id()), "with no view rendered to choose");
    assert_eq!(rendered(&ui), None);
}

#[gpui_kit::test]
fn switching_views_keeps_a_fold_and_a_comment_draft(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, _) = a_long_file_on_a_hub(cx);
    let current = Vec::from_fn(40, |n| format!("line {}\n", n + 1)).concat().replace("line 30", "line thirty");
    hub.set_worktree_file("long.txt", FileContents::Text { text: current, version: None });
    ui.click(down_at_the_end());
    ui.start_comment(&diff, "long.txt", 30);
    ui.paste_text("Keep the number.");
    ui.click("show-current-file");
    ui.wait("the current file", |ui| ui.has("file-lines"));
    ui.click("show-workspace-diff");
    ui.wait("the diff again", |ui| ui.has("diff-lines"));
    assert!(!ui.has(down_at_the_end()));
    let draft = ui.cx.read_entity(&diff.comments, Comments::writing).unwrap();
    assert_eq!(draft.line, 30);
    assert_eq!(draft.text, "Keep the number.");
}
