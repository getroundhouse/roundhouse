//! The app decides how the window shows a diff, so these open on a fake hub holding a made-up diff and base.

#![cfg(test)]

use client_core::fake_hub::{WorkerReads, World};
use desktop::file_diff::{DiffView, FileDiff};
use desktop::shared_choice::OnASwitch as _;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Modifiers, MouseButton, MouseMoveEvent, ScrollDelta, SharedString, TestAppContext,
    point, px,
};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChangedFileAt, CommitId, FileContents, FileDiff as ProtocolFileDiff,
    FileDiffBody, FileVersion, GitDiff, LineCounts, Observation, Observed, Rev, SessionStatus, WorkspaceId,
};

use crate::support::{Diff, FakeHub, Ui};

pub(crate) const BASE: &str = "3f4c19c8a2d1e0b7f6a5c4d3e2f1a0b9c8d7e6f5";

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

/// Opens on a fake hub whose workspaces' diffs are `patch`, with one of two workspaces showing.
pub(crate) fn changed_on_a_fake_hub<'a>(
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

pub(crate) fn a_long_file_on_a_fake_hub(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>, Diff, WorkspaceId) {
    let long = Vec::from_fn(40, |n| format!("line {}\n", n + 1)).concat();
    let (fake, mut ui, diff, other) =
        changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".to_string())]);
    ui.open_diff_of(&diff, "long.txt");
    (fake, ui, diff, other)
}

pub(crate) fn up_at_the_top() -> ElementId {
    ("fold-up", 1_usize).into()
}

pub(crate) fn down_at_the_end() -> ElementId {
    ("fold-down", 34_usize).into()
}

fn shown_as(ui: &Ui<'_>, diff: &Diff) -> DiffView {
    ui.cx.read_entity(&diff.file, FileDiff::shown_as)
}

pub(crate) fn summary_of(workspace: &WorkspaceId, path: &str, version: &str, rev: u64) -> Observation {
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

pub(crate) fn reloading_file_on_a_fake_hub<'a>(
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

#[spec_link::spec("diff/views.md", "the-switch-shows-the-diff-in-one-column-side-by-side-or-as-the-whole-file")]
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
    // In its numbers, since its button to add a comment is over the start of its code.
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

#[spec_link::spec("diff/views.md", "long-lines-scroll-sideways-while-the-line-numbers-stay-where-they-are")]
#[gpui_kit::test]
fn a_long_line_scrolls_sideways_under_its_numbers(cx: &mut TestAppContext) {
    // Far wider than the diff, by more than the most it's scrolled. A longer line would only cost time to lay out.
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

#[spec_link::spec("diff/views.md", "long-lines-scroll-sideways-while-the-line-numbers-stay-where-they-are")]
#[gpui_kit::test]
fn a_comment_stays_where_it_is_as_its_long_line_scrolls_sideways(cx: &mut TestAppContext) {
    let long = "long ".repeat(60);
    let patch = format!(
        "diff --git a/wide.txt b/wide.txt\nnew file mode 100644\nindex 0000000..4b5c6d7\n--- /dev/null\n+++ b/wide.txt\n\
         @@ -0,0 +1,2 @@\n+short\n+{long}\n"
    );
    let mut world = World::default();
    let repo = world.repo("signals");
    let workspace = world.workspace(&repo, "ledger");
    world.chat(&workspace, SessionStatus::Idle, Vec::new());
    world.diffs.insert(workspace.clone(), GitDiff { base_commit: CommitId::from(BASE), patch, truncated: false });
    let comment = protocol::model::DiffComment {
        id: "c1".into(),
        workspace_id: workspace.clone(),
        path: "wide.txt".into(),
        side: protocol::model::DiffSide::New,
        line: 2,
        text: "Shorter?".into(),
        created_at_ms: 1,
        rev: Rev::new(1),
    };
    world.comments.insert(workspace, vec![comment]);
    let fake = FakeHub::holding(world);
    let mut ui = Ui::open_on(cx, &fake);
    ui.wait("a workspace", |ui| ui.view().selected().is_some() && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "wide.txt");
    ui.wait("the comment", |ui| ui.has("edit-c1"));
    let edit = ui.bounds("edit-c1");

    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(-120.), px(0.))));

    assert_eq!(ui.cx.read_entity(&diff.file, |f, _| f.scrolled_across()), px(120.));
    assert_eq!(ui.bounds("edit-c1"), edit, "the comment, with its buttons, where it was");
}

#[spec_link::spec("diff/views.md", "switching-views-keeps-what-you-ve-opened")]
#[gpui_kit::test]
fn switching_views_keeps_what_was_opened(cx: &mut TestAppContext) {
    let (_hub, mut ui, _diff, _) = a_long_file_on_a_fake_hub(cx);
    ui.click(down_at_the_end());
    assert!(!ui.has(down_at_the_end()) && ui.has(up_at_the_top()));

    ui.click(DiffView::Split.id());
    assert!(!ui.has(down_at_the_end()) && ui.has(up_at_the_top()), "side by side keeps open what was open");
    ui.click(DiffView::WholeFile.id());
    ui.click(DiffView::Unified.id());

    assert!(!ui.has(down_at_the_end()), "leaving the whole file, what was open is still open");
    assert!(ui.has(up_at_the_top()), "and what was folded is folded again");
}

/// The button is over the start of the line's code, and shows while the line is hovered.
#[spec_link::spec("diff/comments.md", "to-comment-on-a-line-hover-it-and-click-its-add-button")]
#[gpui_kit::test]
fn a_line_s_add_button_starts_a_comment_on_it_and_one_on_a_line_both_sides_have_goes_on_the_new_side(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    let writing = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::writing);
    let on = |side, line| protocol::model::CommentDraft {
        path: "long.txt".into(),
        side,
        line,
        editing: None,
        text: String::new(),
    };
    assert!(ui.has("add-comment-new-28") && !ui.has("add-comment-old-28"), "line 28 is on both sides");

    hovered(&mut ui, "add-comment-new-28");
    ui.click("add-comment-new-28");

    assert_eq!(writing(&ui), Some(on(protocol::model::DiffSide::New, 28)), "on the file as it is now");
    assert!(ui.has("save-comment") && ui.has("cancel-comment"), "its box is open");
    assert!(ui.bounds("save-comment").top() > ui.bounds("add-comment-new-28").bottom(), "below its line");
    ui.send(MouseMoveEvent { position: point(px(1.), px(1.)), pressed_button: None, modifiers: Modifiers::default() });
    assert!(ui.visible("add-comment-new-28"), "the line's add button still shows, with the pointer off it");
    assert!(!ui.visible("add-comment-new-27"), "as another line's doesn't");
    hovered(&mut ui, "add-comment-old-30");
    ui.click("add-comment-old-30");
    assert_eq!(writing(&ui), Some(on(protocol::model::DiffSide::Old, 30)), "a removed line has only its old side");
}

/// The pointer on the line `button` adds a comment to, which shows the button.
fn hovered(ui: &mut Ui<'_>, button: &'static str) {
    let position = ui.bounds(button).center();
    ui.send(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() });
}
