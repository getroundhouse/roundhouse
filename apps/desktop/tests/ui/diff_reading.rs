//! Reading a diff's lines in the viewer the file tab's lines are in: selecting and copying them in each view, finding
//! in them, and the place and what's selected kept as lines open and comments are written.

#![cfg(test)]

use std::fmt::Write as _;

use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{
    AppContext as _, Bounds, ElementId, Focusable as _, InputEvent as _, MouseButton, Pixels, Point, ScrollDelta,
    ScrollEvent, TestAppContext, point, px,
};
use spec_link::spec;

use desktop::file_diff::FileDiff;
use protocol::model::{CommentDraft, DiffSide};

use crate::diff_lines::{PATCH, changed_on_a_fake_hub};
use crate::support::{Diff, FakeHub, Ui};

/// `a.txt` with a tab on a line both sides have and one added, as `PATCH` changes it.
const TABBED: &str = "diff --git a/a.txt b/a.txt
index 5626abf..814f4a4 100644
--- a/a.txt
+++ b/a.txt
@@ -1,2 +1,3 @@
 one
-\tsome = 1;
+\tsome = 2;
+\ttwo = 2;
";

fn copied(ui: &Ui<'_>) -> Option<String> {
    ui.cx.read_from_clipboard().and_then(|item| item.text())
}

/// Puts the keyboard on the lines, and copies every one of them it's on.
fn copy_every_line(ui: &mut Ui<'_>, diff: &Diff) -> Option<String> {
    ui.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
    let file = diff.file.clone();
    ui.cx.update_window(ui.handle, |_, window, cx| window.focus(&file.focus_handle(cx), cx)).unwrap();
    ui.frame();
    ui.press("secondary-a");
    ui.press("secondary-c");
    copied(ui)
}

fn drag(ui: &mut Ui<'_>, from: Point<Pixels>, to: Point<Pixels>) {
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.pointer_move(from, None, cx);
            window.pointer_down(from, MouseButton::Left, cx);
            window.pointer_move(to, Some(MouseButton::Left), cx);
            window.pointer_up(to, MouseButton::Left, cx);
        })
        .unwrap();
    ui.frame();
}

/// `long.txt`, of 200 lines, as `PATCH` changes it, its line `wide` too long to see the end of.
fn a_long_file(cx: &mut TestAppContext, wide: Option<u32>) -> (FakeHub, Ui<'_>, Diff) {
    let long = (1..=200).fold(String::new(), |mut text, n| {
        let tail = if Some(n) == wide { " and on".repeat(80) } else { String::new() };
        _ = writeln!(text, "line {n}{tail}");
        text
    });
    let (hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".into())]);
    ui.open_diff_of(&diff, "long.txt");
    (hub, ui, diff)
}

fn bounds_of(ui: &mut Ui<'_>, id: impl Into<ElementId>) -> Bounds<Pixels> {
    ui.frame();
    let id = id.into();
    ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap()
}

#[gpui_kit::test]
#[spec("diff/lines.md", "a-diff-s-lines-select-as-a-file-s-do-and-c-copies-what-s-selected-tabs-and-all")]
#[spec("diff/lines.md", "side-by-side-what-s-selected-keeps-to-its-side")]
fn every_line_shown_is_copied_with_its_tabs_in_each_view_and_side_by_side_one_side_s(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, TABBED, &[("a.txt", "one\n\tsome = 1;\n".into())]);
    ui.open_diff_of(&diff, "a.txt");

    ui.click("diff-unified");
    let one_column = "one\n\tsome = 1;\n\tsome = 2;\n\ttwo = 2;";
    assert_eq!(copy_every_line(&mut ui, &diff).as_deref(), Some(one_column), "the line removed too");
    ui.click("diff-whole-file");
    assert_eq!(copy_every_line(&mut ui, &diff).as_deref(), Some(one_column));
    ui.click("diff-split");
    let new = "one\n\tsome = 2;\n\ttwo = 2;";
    assert_eq!(copy_every_line(&mut ui, &diff).as_deref(), Some(new), "only the side with the keyboard");
}

#[gpui_kit::test]
fn a_diff_opened_has_the_keyboard_on_its_lines_once_they_show(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, TABBED, &[("a.txt", "one\n\tsome = 1;\n".into())]);
    ui.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(String::new()));
    ui.open_diff_of(&diff, "a.txt");

    ui.press("secondary-a");
    ui.press("secondary-c");
    assert_eq!(copied(&ui).as_deref(), Some("one\n\tsome = 1;\n\tsome = 2;\n\ttwo = 2;"), "with no click first");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "f-opens-the-find-bar-over-a-diff-one-bar-over-both-sides")]
fn cmd_f_finds_in_the_lines_shown_of_both_sides_and_in_lines_once_they_re_opened(cx: &mut TestAppContext) {
    let long = (1..=40).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n}");
        text
    });
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".into())]);
    ui.open_diff_of(&diff, "long.txt");
    let says = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::find_says);

    ui.click("diff-unified");
    ui.press("secondary-f");
    ui.input("line 2");
    assert_eq!(says(&ui).as_deref(), Some("1 of 3"), "27 to 29, and none of 20 to 26, which are folded");
    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(7..27, cx));
    ui.frame();
    assert_eq!(says(&ui).as_deref(), Some("8 of 10"), "20 to 26 too, once they're opened, above the match shown");

    ui.press("escape");
    ui.click("diff-split");
    ui.press("secondary-f");
    ui.input("line 3");
    assert_eq!(says(&ui).as_deref(), Some("1 of 7"), "30 to 33 on the old side, and 31 to 33 on the new");
}

#[gpui_kit::test]
#[spec(
    "diff/lines.md",
    "opening-a-fold-or-adding-a-comment-leaves-the-line-at-the-top-of-the-view-where-it-is-and-what-s-selected-selected"
)]
fn lines_opened_above_and_a_comment_started_leave_the_top_line_and_what_s_selected(cx: &mut TestAppContext) {
    // Away from the change, lines that repeat, as code's blank lines and closing braces do.
    let long = (1..=40).fold(String::new(), |mut text, n| {
        let line = match n % 3 {
            _ if (27..=33).contains(&n) => format!("line {n}"),
            0 => "}".to_string(),
            1 => String::new(),
            _ => "    x".to_string(),
        };
        _ = writeln!(text, "{line}");
        text
    });
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".into())]);
    ui.open_diff_of(&diff, "long.txt");
    ui.click("diff-unified");
    // The text at the top, and where line 22, a blank one, is, since the text alone could be another line's.
    let top = |ui: &mut Ui<'_>| {
        let text = ui.cx.read_entity(&diff.file, FileDiff::line_at_the_top);
        (text, bounds_of(ui, "add-comment-new-22").top())
    };
    let selected = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::selected_text);
    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(7..27, cx));
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(0.), px(-200.))));
    let (from, to) = (bounds_of(&mut ui, "add-comment-new-20"), bounds_of(&mut ui, "add-comment-new-21"));
    drag(&mut ui, point(from.right() + px(30.), from.center().y), point(to.right() + px(30.), to.center().y));
    let (before, chosen) = (top(&mut ui), selected(&ui));
    assert!(before.0.is_some() && chosen.is_some(), "{before:?} {chosen:?}");

    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(1..7, cx));
    assert_eq!((top(&mut ui), selected(&ui)), (before.clone(), chosen.clone()), "lines opened above it");
    ui.start_comment(&diff, "long.txt", 22);
    assert_eq!((top(&mut ui), selected(&ui)), (before, chosen), "a comment started below it");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "a-comment-and-the-box-a-comment-is-written-in-are-as-tall-as-what-s-in-them-in-whole-lines")]
fn a_comment_box_grows_as_it_s_typed_in_side_by_side_and_keeps_its_keys_from_the_lines(cx: &mut TestAppContext) {
    let long = (1..=40).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n}");
        text
    });
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".into())]);
    ui.open_diff_of(&diff, "long.txt");
    ui.click("diff-split");
    ui.start_comment(&diff, "long.txt", 30);
    let below = |ui: &mut Ui<'_>| ui.add_button(1, "new", 31).top();
    let (field, line) = (bounds_of(&mut ui, "comment-draft"), below(&mut ui));
    assert!(field.bottom() <= line, "{field:?} over the line below it at {line:?}");

    ui.input(&"a long comment that wraps across the box ".repeat(12));
    ui.press("secondary-a");

    let (grown, line_now) = (bounds_of(&mut ui, "comment-draft"), below(&mut ui));
    assert!(grown.size.height > field.size.height, "it grew as its words wrapped: {field:?} to {grown:?}");
    assert!(grown.bottom() <= line_now, "{grown:?} over the line below it at {line_now:?}");
    assert_eq!(((line_now - line) / look::CodeLines::File.height()).fract(), 0., "by whole lines");
    assert!(grown.size.width > bounds_of(&mut ui, "diff-lines").size.width / 2., "across both sides");
    let lines_selected = ui.cx.read_entity(&diff.file, FileDiff::selected_text);
    assert_eq!(lines_selected, None, "⌘A selected what's typed, and nothing of the lines");
}

#[gpui_kit::test]
#[spec("diff.md", "to-comment-hover-a-line-and-click-its-add-button", unconfirmed)]
fn a_line_s_add_button_starts_a_comment_on_it_on_either_side_scrolled_sideways_and_under_lines_opened(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, diff) = a_long_file(cx, Some(22));
    ui.click("diff-split");
    let writing = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::writing).map(|draft| (draft.side, draft.line));
    // It shows on the line the pointer is over.
    let add = |ui: &mut Ui<'_>, column: usize, side: &str, line: u32| {
        let over = ui.add_button(column, side, line).center();
        ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_move(over, None, cx)).unwrap();
        ui.frame();
        ui.click_at(over);
    };

    add(&mut ui, 0, "old", 30);
    assert_eq!(writing(&ui), Some((DiffSide::Old, 30)));
    add(&mut ui, 1, "new", 31);
    assert_eq!(writing(&ui), Some((DiffSide::New, 31)), "on a line both sides have");
    add(&mut ui, 0, "new", 32);
    assert_eq!(writing(&ui), Some((DiffSide::New, 32)), "from its old side too");
    // So the wheel is over the lines, rather than the box, which scrolls what's typed.
    ui.click("cancel-comment");

    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(20..27, cx));
    // Over the old side's code, since the middle of the lines is the line between the sides.
    let code = ui.add_button(0, "old", 30).center() + point(px(100.), px(0.));
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            let wheel = ScrollEvent {
                position: code,
                delta: ScrollDelta::Pixels(point(px(-120.), px(0.))),
                ..ScrollEvent::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
        })
        .unwrap();
    assert_eq!(ui.cx.read_entity(&diff.file, FileDiff::scrolled_across), px(120.), "by line 22, opened above");
    add(&mut ui, 0, "old", 30);
    assert_eq!(writing(&ui), Some((DiffSide::Old, 30)), "with the code scrolled sideways, under lines opened");
    add(&mut ui, 1, "new", 29);
    assert_eq!(writing(&ui), Some((DiffSide::New, 29)));
    add(&mut ui, 0, "new", 33);
    assert_eq!(writing(&ui), Some((DiffSide::New, 33)));
}

#[gpui_kit::test]
#[spec(
    "diff.md",
    "a-switch-at-the-right-end-of-the-bar-shows-the-diff-in-one-column-side-by-side-or-as-the-whole-file",
    unconfirmed
)]
fn switching_to_side_by_side_and_back_keeps_the_line_at_the_top_and_the_find_bar(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    ui.click("diff-unified");
    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(34..201, cx));
    let top = |ui: &mut Ui<'_>| {
        ui.frame();
        ui.cx.read_entity(&diff.file, FileDiff::line_at_the_top)
    };
    let says = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::find_says);
    ui.scroll("diff-lines", ScrollDelta::Pixels(point(px(0.), px(-1000.))));
    let before = top(&mut ui);
    assert!(before.as_deref().is_some_and(|line| line != "line 27"), "{before:?}");
    ui.press("secondary-f");
    ui.input("line 1");
    let looking = says(&ui);
    assert!(looking.as_deref().is_some_and(|says| says.ends_with(" of 100")), "100 to 199: {looking:?}");

    ui.click("diff-split");
    assert_eq!(top(&mut ui), before, "side by side");
    let both = says(&ui);
    assert!(both.as_deref().is_some_and(|says| says.ends_with(" of 200")), "on both sides: {both:?}");
    ui.click("diff-unified");
    assert_eq!(top(&mut ui), before, "and in one column again");
    assert_eq!(says(&ui), looking, "looking for what it was");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "f-opens-the-find-bar-over-a-diff-one-bar-over-both-sides")]
fn cmd_f_straight_after_switching_to_side_by_side_finds_in_both_sides(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    ui.click("diff-unified");
    // Pressed before the lines side by side are put in, as a key straight after a click is.
    ui.cx.update_window(ui.handle, |_, window, cx| crate::support::click(window, "diff-split", cx)).unwrap();
    ui.press("secondary-f");
    ui.input("line 3");
    let says = ui.cx.read_entity(&diff.file, FileDiff::find_says);
    assert_eq!(says.as_deref(), Some("1 of 7"), "30 to 33 on the old side, and 31 to 33 on the new");
}

#[gpui_kit::test]
#[spec("files/lines.md", "escape-or-the-bar-s-close-button-closes-it")]
fn escape_in_a_comment_s_box_leaves_the_find_bar_open(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    ui.press("secondary-f");
    ui.input("line 3");
    let says = |ui: &Ui<'_>| ui.cx.read_entity(&diff.file, FileDiff::find_says);
    let open = says(&ui);
    assert!(open.is_some());
    ui.start_comment(&diff, "long.txt", 31);

    ui.press("escape");

    assert_eq!(says(&ui), open, "only with the keyboard in the bar or the lines");
}

fn lines_shown(ui: &mut Ui<'_>, line: u32) -> bool {
    let id = ElementId::Name(format!("add-comment-new-{line}").into());
    ui.cx.update_window(ui.handle, |_, window, _| !window.find_all(id).is_empty()).unwrap()
}

/// Clicks `path`'s row in Changes and waits for its diff to be read, one task at a time, so its lines aren't made yet.
fn choose_and_read(ui: &mut Ui<'_>, diff: &Diff, path: &str) {
    let row = format!("file-{path}");
    ui.cx.update_window(ui.handle, |_, window, cx| crate::support::click(window, row, cx)).unwrap();
    let read = |ui: &mut Ui<'_>| ui.cx.read_entity(&diff.file, |f, cx| f.file(cx).is_some_and(|f| f.path() == path));
    ui.wait_a_task_at_a_time(&format!("{path} read"), read);
    ui.redraw();
}

/// A file's lines are made off the main thread, so the frames before they're put in would show the last file's.
#[gpui_kit::test]
fn a_file_shown_in_place_of_another_shows_none_of_the_last_file_s_lines_while_the_new_lines_are_made(
    cx: &mut TestAppContext,
) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    ui.frame();
    assert!(lines_shown(&mut ui, 31), "long.txt's lines");

    choose_and_read(&mut ui, &diff, "other.txt");

    assert!(!lines_shown(&mut ui, 31), "none of long.txt's lines in the frame other.txt is read in");
    ui.wait("other.txt's lines", |ui| lines_shown(ui, 1));
}

/// Lines go in only for the file they were made for, so ones still being made as another file is chosen are dropped,
/// and the file chosen starts at its top with none of the other's lines.
#[gpui_kit::test]
fn lines_made_for_a_file_chosen_away_from_never_show(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    ui.open_diff_of(&diff, "other.txt");
    choose_and_read(&mut ui, &diff, "long.txt");

    // Before a.txt's diff is read, while long.txt's lines are made.
    choose_and_read(&mut ui, &diff, "a.txt");

    assert!(!lines_shown(&mut ui, 31), "none of long.txt's lines under a.txt's bar");
    ui.wait("a.txt's lines", |ui| lines_shown(ui, 1));
    assert!(!lines_shown(&mut ui, 31));
    let top = ui.cx.read_entity(&diff.file, FileDiff::line_at_the_top);
    assert_eq!(top.as_deref(), Some("one"), "at its top");
}

#[gpui_kit::test]
fn the_numbers_are_as_wide_before_lines_open_as_after(cx: &mut TestAppContext) {
    // In one column, whose two lanes of numbers are wider than the least the numbers take.
    let long = (1..=10_000).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n}");
        text
    });
    let (_hub, mut ui, diff, _) = changed_on_a_fake_hub(cx, PATCH, &[("long.txt", long), ("a.txt", "one\n".into())]);
    ui.open_diff_of(&diff, "long.txt");
    ui.click("diff-unified");
    // Where the numbers end.
    let end = |ui: &mut Ui<'_>| ui.add_button(0, "new", 31).right();
    let before = end(&mut ui);

    ui.cx.update_entity(&diff.file, |f, cx| f.open_folded(9_990..10_001, cx));

    let after = end(&mut ui);
    assert_eq!(after, before, "as wide as 10,000 needs, from the start");
}

/// A save the hub refuses gives the comment back in its box, which takes the keyboard back from the lines, where the
/// save left it.
#[gpui_kit::test]
fn a_comment_given_back_takes_the_keyboard_from_the_lines(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff) = a_long_file(cx, None);
    let lines = ui.cx.read_entity(&diff.file, FileDiff::focus_handle);
    let on_the_lines = ui.cx.update_window(ui.handle, |_, window, _| lines.is_focused(window)).unwrap();
    assert!(on_the_lines, "a diff opened has the keyboard on its lines");
    let saving = CommentDraft {
        path: "long.txt".to_string(),
        side: DiffSide::New,
        line: 31,
        editing: None,
        text: "Why?".to_string(),
    };

    let giving = |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        diff.file.update(cx, |f, cx| f.give_back_writing(saving, window, cx));
    };
    ui.cx.update_window(ui.handle, |_, window, cx| giving(window, cx)).unwrap();
    ui.frame();
    ui.input(" Really?");

    let typed = ui.cx.read_entity(&diff.file, FileDiff::writing).map(|writing| writing.text);
    assert_eq!(typed.as_deref(), Some("Why? Really?"));
}
