use std::num::NonZeroU32;
use std::ops::{Range, RangeInclusive};

use gpui_kit::{AppContext as _, Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext, px};

use crate::testing::{caret_line, editor, numbered, showing, showing_nothing, top_line, widened};
use crate::{CodeView, Colours, Lines, LongLines};

fn follow(view: &Entity<CodeView>, lines: RangeInclusive<u32>, cx: &mut VisualTestContext) {
    let (first, last) = lines.into_inner();
    let lines = NonZeroU32::new(first).unwrap()..=NonZeroU32::new(last).unwrap();
    view.update(cx, |view, cx| view.show_lines(lines, cx));
    cx.run_until_parked();
}

fn marked(view: &Entity<CodeView>, cx: &VisualTestContext) -> Option<Range<usize>> {
    cx.read_entity(view, |view, _| view.marked())
}

/// About a fifth of the way down, with only whole rows above it.
fn near_the_top(view: &Entity<CodeView>, rows: Range<usize>, cx: &VisualTestContext) {
    let row = rows.start;
    assert_eq!(caret_line(view, cx), row);
    assert_eq!(marked(view, cx), Some(rows));
    assert!(cx.read_entity(view, CodeView::selected).is_empty());
    cx.read_entity(&editor(view, cx), |editor, _| {
        let line = editor.row_bounds(row).unwrap();
        let text = editor.text_bounds().unwrap();
        let height = editor.line_height().unwrap();
        let above = line.top() - text.top();
        assert!((above - text.size.height / 5.0).abs() <= height, "line {line:?}, viewport {text:?}");
        assert_eq!(above - height * (above / height).round(), px(0.0));
    });
}

#[gpui_kit::test]
fn a_link_lands_near_the_top_even_as_the_file_first_wraps(cx: &mut TestAppContext) {
    let (view, cx) = showing_nothing(cx);
    view.update_in(cx, |view, window, cx| {
        let lines = Lines::new(widened(&numbered(200)), Colours::Plain);
        view.set_long_lines(LongLines::Wrap, window, cx);
        view.show(lines, window, cx);
        window.focus(&view.focus_handle(cx), cx);
        view.show_lines(NonZeroU32::new(101).unwrap()..=NonZeroU32::new(105).unwrap(), cx);
    });
    cx.run_until_parked();
    near_the_top(&view, 100..105, cx);
    follow(&view, 100..=100, cx);
    near_the_top(&view, 99..100, cx);
    follow(&view, 1..=1, cx);
    assert_eq!(top_line(&view, cx), 0);
    assert_eq!(marked(&view, cx), Some(0..1));
}

#[gpui_kit::test]
fn scrolling_keeps_the_mark_and_escape_clears_it_without_moving_anything(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));
    follow(&view, 101..=105, cx);
    near_the_top(&view, 100..105, cx);
    let before = cx.read_entity(&view, CodeView::scrolled);
    editor(&view, cx).update(cx, |editor, cx| editor.scroll_by_y_f64(-80.0, cx));
    cx.run_until_parked();
    let scrolled = cx.read_entity(&view, CodeView::scrolled);
    assert_ne!(scrolled, before);
    assert_eq!(marked(&view, cx), Some(100..105));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(marked(&view, cx), None);
    assert_eq!(cx.read_entity(&view, CodeView::scrolled), scrolled);
    assert_eq!(caret_line(&view, cx), 100);

    follow(&view, 101..=105, cx);
    near_the_top(&view, 100..105, cx);
}

#[gpui_kit::test]
fn escape_closes_find_before_clearing_the_link(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));
    follow(&view, 101..=105, cx);
    view.update_in(cx, CodeView::find);
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert_eq!(cx.read_entity(&view, CodeView::find_says), None);
    assert_eq!(marked(&view, cx), Some(100..105));
    cx.simulate_keystrokes("escape");
    assert_eq!(marked(&view, cx), None);
}

#[gpui_kit::test]
fn moving_the_caret_selecting_or_typing_clears_the_mark(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));
    view.update_in(cx, |view, window, cx| view.set_editable(true, window, cx));
    follow(&view, 101..=105, cx);
    cx.simulate_keystrokes("right left");
    assert_eq!(marked(&view, cx), None, "coming back doesn't restore the mark");

    follow(&view, 101..=105, cx);
    cx.simulate_keystrokes("shift-right");
    assert_eq!(marked(&view, cx), None);
    assert_eq!(cx.read_entity(&view, CodeView::selected), "l");

    follow(&view, 101..=105, cx);
    cx.simulate_input("new ");
    assert_eq!(marked(&view, cx), None);
    assert!(cx.read_entity(&view, |view, _| view.text()).contains("new line 100"));
}

#[gpui_kit::test]
fn clicking_at_the_caret_also_clears_the_mark(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));
    follow(&view, 101..=105, cx);
    let caret =
        cx.read_entity(&editor(&view, cx), |editor, _| editor.prepaint_caret_geometry().unwrap().cursor_bounds());
    cx.simulate_click(caret.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(marked(&view, cx), None);
    assert_eq!(cx.read_entity(&editor(&view, cx), |editor, _| editor.cursor_position().character), 0);
    assert_eq!(caret_line(&view, cx), 100);
}

#[gpui_kit::test]
fn the_last_line_is_marked_but_a_stale_link_past_it_marks_nothing(cx: &mut TestAppContext) {
    let text = format!("{}last", numbered(200));
    let (view, cx) = showing(cx, &text);
    follow(&view, 201..=201, cx);
    assert_eq!(marked(&view, cx), Some(200..201));
    assert!(cx.read_entity(&editor(&view, cx), |editor, _| editor.row_bounds(200).is_some()));

    follow(&view, 198..=u32::MAX, cx);
    assert_eq!(marked(&view, cx), Some(197..201));
    assert_eq!(caret_line(&view, cx), 197);

    follow(&view, u32::MAX..=u32::MAX, cx);
    assert_eq!(marked(&view, cx), None);
    assert_eq!(cx.read_entity(&editor(&view, cx), |editor, _| editor.cursor()), text.len());
}
