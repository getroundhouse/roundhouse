//! The app decides how the window shows a diff, so these open on a fake hub holding a made-up diff and base.

#![cfg(test)]

use client_core::fake_hub::World;
use desktop::file_diff::{DiffView, FileDiff};
use desktop::shared_choice::OnASwitch as _;
use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, ElementId, Modifiers, MouseButton, MouseMoveEvent, ScrollDelta, SharedString, TestAppContext,
    point, px,
};
use protocol::model::{CommitId, DiffSide, FileContents, GitDiff, Rev, SessionStatus, WorkspaceId};
use spec_link::spec;

use crate::diff_read_again::BASE;
use crate::support::{Diff, FakeHub, Ui};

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

/// A fold is a line tall, and its arrows, small buttons, reach a little past it, over the lines either side.
#[gpui_kit::test]
#[spec("diff/lines.md", "a-fold-is-one-line-tall")]
fn a_fold_s_arrows_reach_past_it_but_not_over_a_line_s_add_button_or_out_of_the_view(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    ui.click("diff-unified");
    let (lines, up) = (ui.bounds("diff-lines"), ui.bounds(up_at_the_top()));
    assert!(up.top() >= lines.top(), "the top fold's arrow is whole: {up:?} in {lines:?}");

    ui.click_at(point(up.center().x, up.top() + px(1.)));
    let shown = |ui: &Ui<'_>, line: u32| ui.cx.read_entity(&diff.file, |f, _| f.shows_line(line));
    assert_eq!(shown(&ui, 7).as_deref(), Some("line 7"), "a click at its top edge opens it");

    // Side by side, where the numbers' column is only as wide as two arrows, and the old side's numbers are under
    // the fold's.
    ui.click("diff-split");
    let add = ui.add_button(0, "new", 33);
    let down = ui.bounds(down_at_the_end());
    let both = down.intersect(&add);
    assert!(
        both.size.height > px(0.) && both.size.width > px(0.),
        "the arrow below line 33 reaches it: {down:?} {add:?}"
    );
    // At its left, since a click lets go a pixel to the right of where it pressed.
    ui.click_at(point(both.left() + px(0.25), both.center().y));
    let writing = ui.cx.read_entity(&diff.file, FileDiff::writing).map(|draft| (draft.side, draft.line));
    assert_eq!(writing, Some((DiffSide::New, 33)), "the line's add button has the click");
    assert!(ui.has(down_at_the_end()), "and the fold stays shut");
}

#[gpui_kit::test]
#[spec("diff/views.md", "the-switch-shows-the-diff-in-one-column-side-by-side-or-as-the-whole-file")]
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
    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::selected_text).as_deref(), Some(copied), "the line removed too");
    assert_eq!(ui.cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(copied));
}

#[gpui_kit::test]
#[spec(
    "diff/views.md",
    "in-one-column-long-lines-scroll-sideways-while-the-line-numbers-and-the-comments-stay-where-they-are"
)]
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
    let across = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::scrolled_across);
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

#[gpui_kit::test]
#[spec(
    "diff/views.md",
    "in-one-column-long-lines-scroll-sideways-while-the-line-numbers-and-the-comments-stay-where-they-are"
)]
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
        side: DiffSide::New,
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

    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::scrolled_across), px(120.));
    assert_eq!(ui.bounds("edit-c1"), edit, "the comment, with its buttons, where it was");
}

#[gpui_kit::test]
#[spec("diff/views.md", "switching-views-keeps-what-you-ve-opened")]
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

/// The button is in the line's gutter, and shows while the pointer is on the line, or while it's being commented on.
#[gpui_kit::test]
#[spec("diff/comments.md", "to-comment-on-a-line-hover-it-and-click-its-add-button")]
fn the_line_being_commented_on_stays_marked_with_its_add_button_and_its_box_below_it(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = a_long_file_on_a_fake_hub(cx);
    ui.click(DiffView::Unified.id());
    let pointer_at = |ui: &mut Ui<'_>, position| {
        ui.send(MouseMoveEvent { position, pressed_button: None, modifiers: Modifiers::default() });
    };
    let line = ui.bounds("add-comment-new-28").center();
    pointer_at(&mut ui, line);
    assert!(ui.visible("add-comment-new-28") && !ui.visible("add-comment-new-27"), "on the line the pointer is on");

    ui.click("add-comment-new-28");

    let writing = ui.cx.read_entity(&diff.file, FileDiff::writing).map(|draft| (draft.side, draft.line));
    assert_eq!(writing, Some((DiffSide::New, 28)));
    assert!(ui.has("save-comment") && ui.has("cancel-comment"), "its box is open");
    assert!(ui.bounds("save-comment").top() > ui.bounds("add-comment-new-28").bottom(), "below its line");
    pointer_at(&mut ui, point(px(1.), px(1.)));
    assert!(ui.visible("add-comment-new-28"), "the line's add button still shows, with the pointer off it");
    assert!(!ui.visible("add-comment-new-27"), "as another line's doesn't");
}
