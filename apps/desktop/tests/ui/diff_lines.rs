//! A file's lines in the file tab: the lines git left out, which fold and open, how they're shown, and selecting
//! them to copy. The worker reads a diff and the file it was taken from, and how the window shows them is the app's,
//! so these open on a fake hub holding a made-up diff and base, with no worker to wait for.

#![cfg(test)]

use std::fmt::Write as _;

use client_core::fake_hub::{WorkerReads, World};
use desktop::file_diff::{DiffView, FileDiff};
use desktop::shared_choice::OnASwitch as _;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, ElementId, MouseButton, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff as ProtocolFileDiff,
    FileDiffBody, FileVersion, GitDiff, LineCounts, Observation, Observed, Rev, SessionStatus, WorkspaceId,
};

use crate::support::{Diff, FakeHub, Ui};

const BASE: &str = "3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5";

/// What git says of a change to line 30 of `long.txt`, 40 lines long, with three lines either side, and of one that
/// adds `other.txt`, and one that adds a line to `a.txt`.
const PATCH: &str = "diff --git a/a.txt b/a.txt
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

/// The window on a fake hub holding two workspaces that each make the changes in `patch` to a base that holds each of
/// `base`, by its path, with one showing, and its sidebar of changes open, and the other workspace. The hub goes with
/// the test, so it's returned to be kept.
fn changed_on_a_fake_hub<'a>(
    cx: &'a mut TestAppContext,
    patch: &str,
    base: &[(&str, String)],
) -> (FakeHub, Ui<'a>, Diff, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspaces = ["ledger", "points"].map(|name| world.workspace(&repo, name));
    let base_commit = CommitId::from("3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5");
    for workspace in &workspaces {
        world.chat(workspace, SessionStatus::Idle, Vec::new());
        let diff = GitDiff { base_commit: base_commit.clone(), patch: patch.to_string(), truncated: false };
        world.diffs.insert(workspace.clone(), diff);
    }
    for (path, text) in base {
        world.base_files.insert((*path).to_string(), FileContents::Text { text: text.clone() });
    }
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let showing = ui.view().selected().cloned().unwrap();
    let other = workspaces.into_iter().find(|w| *w != showing).unwrap();
    let diff = ui.open_changes();
    (fake, ui, diff, other)
}

/// [`changing_a_long_file`] on a fake hub, in the first of [`changed_on_a_fake_hub`]'s workspaces, with the other.
fn a_long_file_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Diff, WorkspaceId) {
    let long = Vec::from_fn(40, |n| format!("line {}\n", n + 1)).concat();
    let (fake, mut ui, diff, other) =
        changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".to_string())]);
    ui.open_diff_of(&diff, "long.txt");
    (fake, ui, diff, other)
}

/// The arrow on the fold of the lines above the first change, which opens the lines just above it.
fn up_at_the_top() -> ElementId {
    ("fold-up", 1_usize).into()
}

/// The arrow on the fold of the lines below the change, which opens the lines just below it.
fn down_at_the_end() -> ElementId {
    ("fold-down", 34_usize).into()
}

fn shown_as(ui: &Ui<'_>, diff: &Diff) -> DiffView {
    ui.cx.read_entity(&diff.file, FileDiff::shown_as)
}

#[gpui_kit::test]
fn the_lines_git_left_out_open_from_the_change_a_step_at_a_time(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    assert!(ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()), "the file as it was fills in the folds");
    assert!(ui.has(up_at_the_top()) && ui.has(down_at_the_end()));

    ui.click(up_at_the_top());

    assert!(ui.has(up_at_the_top()), "twenty of the 26 lines above the change show, and the rest stay folded");
    ui.click(up_at_the_top());
    assert!(!ui.has(up_at_the_top()), "and the rest show the next time");
    ui.click(down_at_the_end());
    assert!(!ui.has(down_at_the_end()), "the seven below show at once, as there are fewer than twenty");
}

/// A summary observation listing `path` at `version` as modified.
fn summary_of(workspace: &WorkspaceId, path: &str, version: &str, rev: u64) -> Observation {
    let file = ChangedFile {
        path: path.into(),
        from: None,
        status: ChangeStatus::Modified,
        lines: Some(LineCounts { added: 2, removed: 1 }),
        version: Some(FileVersion::from(version.to_string())),
        name_not_utf8: false,
    };
    let summary = ChangeSummary::listing_at_most(CommitId::from(BASE), vec![file], 100);
    Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: Observed::Current { value: summary },
        rev: Rev::new(rev),
    }
}

/// A fake-hub workspace whose `path` starts with `base` and serves `diffs` across successive file-diff reads.
fn reloading_file_on_a_fake_hub<'a>(
    cx: &'a mut TestAppContext,
    path: &str,
    base: String,
    diffs: Vec<(&str, String)>,
) -> (FakeHub, Ui<'a>, Diff, WorkspaceId) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.base_files.insert(path.to_string(), FileContents::Text { text: base });
    let mut reads = WorkerReads::default();
    let pages = diffs
        .into_iter()
        .map(|(version, patch)| ProtocolFileDiff {
            base_commit: CommitId::from(BASE),
            version: Some(FileVersion::from(version.to_string())),
            body: FileDiffBody::Patch { patch, next_line: None },
        })
        .collect();
    reads.file_diffs.insert((ChangedFileAt { untracked: false, path: path.to_string() }, 0), pages);
    world.worker_reads.insert(workspace.clone(), reads);
    world.observations = vec![summary_of(&workspace, path, "v1", 1)];
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, path);
    (fake, ui, diff, workspace)
}

/// Over the 4 MB of text the hub sends at once, so its lines are read as they open, rather than with the file.
#[gpui_kit::test]
fn the_lines_of_a_file_too_big_to_read_whole_are_read_as_they_open(cx: &mut TestAppContext) {
    let lines = (1..=200_000).fold(String::new(), |mut text, n| {
        let _ = writeln!(text, "line {n:>20}");
        text
    });
    let line = |n: u32| format!("line {n:>20}");
    let head = "diff --git a/big.txt b/big.txt\nindex 1111111..2222222 100644\n--- a/big.txt\n+++ b/big.txt\n";
    let hunk_mid = format!(
        "@@ -99997,7 +99997,8 @@\n {}\n {}\n {}\n-{}\n+line one hundred thousand\n+and one\n {}\n {}\n {}\n",
        line(99_997),
        line(99_998),
        line(99_999),
        line(100_000),
        line(100_001),
        line(100_002),
        line(100_003),
    );
    let hunk_top =
        format!("@@ -1,5 +1,5 @@\n {}\n-{}\n+line two\n {}\n {}\n {}\n", line(1), line(2), line(3), line(4), line(5));
    let first_hunk = format!("{head}{hunk_mid}");
    let two_hunks = format!("{head}{hunk_top}{hunk_mid}");
    let (_fake, mut ui, diff, workspace) =
        reloading_file_on_a_fake_hub(cx, "big.txt", lines, vec![("v1", first_hunk), ("v2", two_hunks)]);
    let (below, further) = (("fold-down", 100_004_usize), ("fold-down", 100_024_usize));
    ui.wait("how many lines it has", |ui| ui.cx.read_entity(&diff.file, |f, _| f.has_read_the_base()));
    assert!(ui.has(below) && ui.has(("fold-up", 1_usize)), "folds that open, above the change and to the end");

    ui.click(below);

    let last = format!("line {:>20}", 100_023);
    ui.wait("the twenty lines below the change", |ui| {
        ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024)).is_some_and(|line| line == last)
    });
    assert!(ui.has(further) && !ui.has(below), "the fold starts after them");

    // A change near the top makes the sides again, which keep what was read.
    ui.view().feed().unwrap().take_observation(summary_of(&workspace, "big.txt", "v2", 2));
    ui.wait("the sides made again with the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.is_ready() && f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
    let shown = ui.cx.read_entity(&diff.file, |f, _| f.shows_line(100_024));
    assert_eq!(shown.as_deref(), Some(&*last), "the lines read still show, without being read again");
}

#[gpui_kit::test]
fn what_was_opened_stays_open_when_the_diff_loads_again(cx: &mut TestAppContext) {
    let lines = (1..=40).map(|n| format!("line {n}\n")).collect::<Vec<_>>().concat();
    let one_hunk = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..5c6b7a8 100644\n--- a/long.txt\n+++ b/long.txt\n\
         @@ -27,7 +27,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";
    let two_hunks = "diff --git a/long.txt b/long.txt\nindex 1f2e3d4..9999999 100644\n--- a/long.txt\n+++ b/long.txt\n\
         @@ -1,5 +1,5 @@\n line 1\n-line 2\n+line two\n line 3\n line 4\n line 5\n\
         @@ -27,7 +27,7 @@\n line 27\n line 28\n line 29\n-line 30\n+line thirty\n line 31\n line 32\n line 33\n";
    let (_fake, mut ui, diff, workspace) = reloading_file_on_a_fake_hub(
        cx,
        "long.txt",
        lines,
        vec![("v1", one_hunk.to_string()), ("v2", two_hunks.to_string())],
    );
    ui.click(down_at_the_end());

    ui.view().feed().unwrap().take_observation(summary_of(&workspace, "long.txt", "v2", 2));

    ui.wait("the change near the top", |ui| {
        ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_some_and(|f| f.hunks().len() == 2))
    });
    assert!(!ui.has(down_at_the_end()), "the lines opened below the change are still open");
}

#[gpui_kit::test]
fn what_was_opened_stays_open_while_another_file_shows_and_folds_once_the_tab_closes(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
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
    let (_hub, mut ui, diff, second) = a_long_file_on_a_fake_hub(cx);
    assert_eq!(shown_as(&ui, &diff), DiffView::Unified);

    ui.click(DiffView::Split.id());
    assert_eq!(shown_as(&ui, &diff), DiffView::Split);
    assert!(ui.has(up_at_the_top()), "side by side folds as one column does");
    ui.click(DiffView::WholeFile.id());
    assert_eq!(shown_as(&ui, &diff), DiffView::WholeFile);
    assert!(!ui.has(up_at_the_top()), "nothing folds in the whole file");

    ui.click(SharedString::from(format!("workspace-{second}")));
    ui.wait("the other workspace", |ui| ui.view().selected() == Some(&second) && ui.pane().is_some());
    let other = ui.open_changes();
    ui.open_diff_of(&other, "a.txt");
    assert_eq!(shown_as(&ui, &other), DiffView::WholeFile, "a workspace opened since shows it too");
}

#[gpui_kit::test]
fn lines_dragged_across_are_copied_as_the_file_has_them(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    // Just before the start of a line's code, in its numbers, since its button to add a comment is over the start.
    let start = |ui: &mut Ui<'_>, line: u32| {
        ui.frame();
        let id = ElementId::Name(format!("add-comment-new-{line}").into());
        let button = ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap();
        point(button.left() - px(4.), button.center().y)
    };
    let (from, to) = (start(&mut ui, 28), start(&mut ui, 31) + point(px(400.), px(0.)));

    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.pointer_move(from, None, cx);
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        })
        .unwrap();
    ui.press("secondary-c");

    let copied = "line 28\nline 29\nline 30\nline thirty\nline 31";
    assert_eq!(
        ui.cx.read_entity(&diff.file, |f, _| f.selected_text()).as_deref(),
        Some(copied),
        "the line removed too"
    );
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(copied));
}

#[gpui_kit::test]
fn a_long_line_scrolls_sideways_under_its_numbers(cx: &mut TestAppContext) {
    // Far wider than the diff, by much more than the most it's scrolled, which is all this needs: a longer line would
    // only cost time to lay out.
    let long = "long ".repeat(60);
    let added = |file: &str| {
        format!(
            "diff --git a/{file} b/{file}\nnew file mode 100644\nindex 0000000..4b5c6d7\n--- /dev/null\n+++ b/{file}\n\
             @@ -0,0 +1,2 @@\n+short\n+{long}\n"
        )
    };
    let patch = [added("also-wide.txt"), added("wide.txt")].concat();
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, &patch, &[]);
    ui.open_diff_of(&diff, "wide.txt");
    let across = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, |f, _| f.scrolled_across());
    let button = |ui: &mut Ui<'_>| {
        ui.frame();
        let id = ElementId::Name("add-comment-new-1".into());
        ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap()
    };
    let numbers = button(&mut ui);

    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.), px(0.))));

    assert_eq!(across(&ui), px(120.));
    assert_eq!(button(&mut ui), numbers, "the line numbers, and what's over them, stay where they are");
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(500.), px(0.))));
    assert_eq!(across(&ui), px(0.), "and it goes back no further than the start");
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.), px(0.))));
    ui.open_diff_of(&diff, "also-wide.txt");
    assert_eq!(across(&ui), px(0.), "another file starts at the start of its lines");
}

/// What git says of a change to a paragraph of `notes.md`, and of one that adds `new.md`.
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
+A new file.
";

/// A changed Markdown file can show rendered, with what it removed and then what it added where they were, one it adds
/// as all added, and another file, which has no such view, shows its lines while it's chosen.
#[gpui_kit::test]
fn a_markdown_file_s_diff_shows_rendered_and_another_file_its_lines(cx: &mut TestAppContext) {
    let notes = "# Notes\n\nOne.\n\nThe end.\n".to_string();
    let (_hub, mut ui, diff, _) =
        changed_on_a_fake_hub(cx, &format!("{MARKDOWN}{PATCH}"), &[("notes.md", notes), ("a.txt", "one\n".into())]);
    let rendered = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::rendered);
    ui.open_diff_of(&diff, "notes.md");
    ui.click(DiffView::Rendered.id());
    ui.wait("the diff, rendered", |ui| rendered(ui).as_deref() == Some("Notes\n\nOne.\n\nOne, changed.\n\nThe end."));

    ui.open_diff_of(&diff, "new.md");
    ui.wait("the file it adds, rendered", |ui| rendered(ui).as_deref() == Some("A new file."));

    // Reopening a modified Markdown file while Rendered is already chosen renders it as soon as the base opens, and
    // switching back to Unified shows its lines too.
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
