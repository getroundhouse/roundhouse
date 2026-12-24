//! Drag from a real gutter button and follow the resulting comment through the hub.

#![cfg(test)]

use desktop::file_comments::Comments;
use desktop::file_diff::FileDiff;
use gpui_kit::test::TestEventExt as _;
use gpui_kit::{AppContext as _, MouseButton, Pixels, Point, SharedString, TestAppContext, px, size};
use protocol::model::{CommentDraft, CommentRange, DiffSide, LineSpan};
use test_hub::TestHub;

use crate::diff_lines::changed_on_a_hub;
use crate::support::{Diff, Ui};

const PATH: &str = "trains.txt";
const PATCH: &str = "diff --git a/trains.txt b/trains.txt
--- a/trains.txt
+++ b/trains.txt
@@ -1,5 +1,4 @@
 one
-two
-three
-four
+express
+local
 five
@@ -10,2 +9,2 @@
 ten
-eleven
+night
";

fn open(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, Diff) {
    let base = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\n";
    let (hub, mut ui, diff, _) = changed_on_a_hub(cx, PATCH, &[(PATH, base.into())]);
    ui.open_diff_of(&diff, PATH);
    ui.click("diff-unified");
    (hub, ui, diff)
}

fn writing(ui: &Ui<'_>, diff: &Diff) -> Option<CommentDraft> {
    ui.cx.read_entity(&diff.comments, Comments::writing)
}

pub(crate) fn drag(ui: &mut Ui<'_>, start: Point<Pixels>, end: Point<Pixels>) {
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.pointer_move(start, None, cx);
            window.pointer_down(start, MouseButton::Left, cx);
            window.pointer_move(end, Some(MouseButton::Left), cx);
        })
        .unwrap();
}

pub(crate) fn release(ui: &mut Ui<'_>, end: Point<Pixels>) {
    ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_up(end, MouseButton::Left, cx)).unwrap();
    ui.frame();
}

#[gpui_kit::test]
fn dragging_up_across_a_replacement_keeps_both_ranges_through_reopening_editing_and_chat(cx: &mut TestAppContext) {
    let (hub, mut ui, diff) = open(cx);
    let client = hub.connect("test").unwrap();
    let workspace = ui.view().selected().cloned().unwrap();
    let start = ui.add_button(0, "new", 3).center();
    let end = ui.add_button(0, "old", 2).center();
    drag(&mut ui, start, end);
    assert_eq!(writing(&ui, &diff), None);
    release(&mut ui, end);
    let range = CommentRange {
        old: Some(LineSpan { first: 2, last: 4 }),
        new: Some(LineSpan { first: 2, last: 3 }),
        context: false,
    };
    let draft = writing(&ui, &diff).unwrap();
    assert_eq!((draft.side, draft.line, draft.range), (DiffSide::New, 3, Some(range)));
    assert!(ui.bounds("comment-draft").top() > start.y);
    ui.input("Keep both?");
    ui.wait("the hub to keep the range and text", |_| {
        test_hub::active_workspaces(&client).into_iter().any(|w| {
            w.id == workspace && w.comment_draft.is_some_and(|d| d.range == Some(range) && d.text == "Keep both?")
        })
    });
    ui.open_again_on();
    ui.wait("the same workspace", |ui| ui.view().selected() == Some(&workspace) && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, PATH);
    ui.wait("the restored draft", |ui| ui.has("comment-draft"));
    assert_eq!(writing(&ui, &diff).unwrap().range, Some(range));
    ui.cx.simulate_window_resize(ui.handle, size(px(1620.0), px(860.0)));
    ui.click("diff-split");
    let width = ui.bounds("diff-lines").size.width;
    assert!(ui.bounds("comment-draft").size.width > width / 2.0, "the replacement spans both columns");
    ui.click("save-comment");
    ui.wait("the saved comment", |ui| !ui.comments(&diff).is_empty());
    let saved = ui.comments(&diff).remove(0);
    assert_eq!(saved.range, Some(range));
    ui.pick_item(&format!("comment-actions-{}", saved.id), "Edit");
    assert_eq!(writing(&ui, &diff).unwrap().range, Some(range));
    ui.input(" Why?");
    ui.press("enter");
    ui.wait("the edit on the same range", |ui| {
        ui.comments(&diff).iter().any(|c| c.id == saved.id && c.text == "Keep both? Why?" && c.range == Some(range))
    });
    ui.click(SharedString::from(format!("add-to-chat-{}", saved.id)));
    ui.frame();
    assert_eq!(ui.composer_text(), "`trains.txt` (Removed 2–4 · Added 2–3): Keep both? Why?");
}

#[gpui_kit::test]
fn a_fold_stops_the_drag_and_escape_leaves_the_code_free_to_select(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = open(cx);
    let start = ui.add_button(0, "new", 2).center();
    let end = ui.add_button(0, "new", 9).center();
    drag(&mut ui, start, end);
    ui.press("escape");
    release(&mut ui, end);
    assert!(writing(&ui, &diff).is_none());
    drag(&mut ui, start, end);
    release(&mut ui, end);
    let draft = writing(&ui, &diff).unwrap();
    assert_eq!((draft.side, draft.line), (DiffSide::New, 4));
    assert_eq!(draft.range.unwrap().new, Some(LineSpan { first: 2, last: 4 }));
    assert!(ui.cx.read_entity(&diff.file, FileDiff::selected_text).is_none());
}

#[gpui_kit::test]
fn a_drag_across_the_divider_keeps_the_numbers_of_the_column_where_it_began(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = open(cx);
    ui.cx.simulate_window_resize(ui.handle, size(px(1620.0), px(860.0)));
    ui.click("diff-split");
    let start = ui.add_button(0, "old", 2).center();
    let end = ui.add_button(1, "new", 4).center();
    assert!(end.x > start.x);
    drag(&mut ui, start, end);
    release(&mut ui, end);
    let draft = writing(&ui, &diff).unwrap();
    assert_eq!((draft.side, draft.line), (DiffSide::Old, 5));
    let expected = CommentRange { old: Some(LineSpan { first: 2, last: 5 }), new: None, context: true };
    assert_eq!(draft.range, Some(expected));
    let middle = ui.bounds("diff-lines").center().x;
    assert!(ui.bounds("comment-draft").right() <= middle, "on the old side");
    ui.click("cancel-comment");
    let start = ui.add_button(1, "new", 2).center();
    let end = ui.add_button(0, "old", 3).center();
    drag(&mut ui, start, end);
    release(&mut ui, end);
    let draft = writing(&ui, &diff).unwrap();
    assert_eq!((draft.side, draft.line), (DiffSide::New, 3));
    assert_eq!(draft.range.unwrap().old, None);
    assert_eq!(draft.range.unwrap().new, Some(LineSpan { first: 2, last: 3 }));
    assert!(ui.bounds("comment-draft").left() >= middle, "on the new side");
    ui.cx.simulate_window_resize(ui.handle, size(px(1234.0), px(860.0)));
    let width = ui.bounds("diff-lines").size.width;
    let narrow = ui.bounds("comment-draft");
    assert!(narrow.size.width > width / 2.0, "room for the footer: {narrow:?} within {width:?}");
}

#[gpui_kit::test]
fn a_wrapped_line_counts_once_and_dragging_back_to_the_start_keeps_a_single_line(cx: &mut TestAppContext) {
    let patch = PATCH.replace("+express", &format!("+{}", "express ".repeat(25)));
    let (_hub, mut ui, diff, _) = changed_on_a_hub(cx, &patch, &[]);
    ui.open_diff_of(&diff, PATH);
    ui.click("diff-split");
    let first = ui.add_button(1, "new", 1);
    let wrapped = ui.add_button(1, "new", 2);
    let next = ui.add_button(1, "new", 3);
    assert!(next.top() > wrapped.bottom(), "the text wraps onto another row");
    let end = Point { x: wrapped.center().x, y: next.top() - gpui_kit::px(1.0) };
    drag(&mut ui, first.center(), end);
    release(&mut ui, end);
    assert_eq!(writing(&ui, &diff).unwrap().range.unwrap().new, Some(LineSpan { first: 1, last: 2 }));
    ui.click("cancel-comment");
    let start = ui.add_button(1, "new", 2).center();
    drag(&mut ui, start, first.center());
    release(&mut ui, start);
    let draft = writing(&ui, &diff).unwrap();
    assert_eq!((draft.side, draft.line, draft.range), (DiffSide::New, 2, None));
}

#[gpui_kit::test]
fn a_saved_comment_wraps_on_its_side_without_covering_the_next_line(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = open(cx);
    ui.cx.simulate_window_resize(ui.handle, size(px(1620.0), px(860.0)));
    ui.click("add-comment-new-2");
    ui.paste_text(&"Does the platform number still fit on the station display? ".repeat(4));
    ui.press("enter");
    ui.wait("the saved note", |ui| !ui.comments(&diff).is_empty());
    let id = ui.comments(&diff).remove(0).id;
    let note = SharedString::from(format!("comment-band-{id}"));
    let unified = ui.bounds(note.clone());

    ui.click("diff-split");
    let split = ui.bounds(note);
    assert!(split.left() >= unified.center().x, "on the new side: {split:?}");
    assert!(split.size.height > unified.size.height, "the same words wrap in the narrower column");
    assert!(split.bottom() <= ui.add_button(1, "new", 3).top(), "the next line stays clear of {split:?}");

    ui.pick_item(&format!("comment-actions-{id}"), "Edit");
    assert!(ui.bounds("comment-draft").left() >= unified.center().x, "edit on the same side");
}
