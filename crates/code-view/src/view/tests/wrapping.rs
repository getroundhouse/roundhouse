use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::base::input::RopeExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, IntoElement as _, Pixels, Styled as _, TestAppContext, VisualTestContext, canvas,
    point, px, size,
};

use crate::testing::{editor, numbered, showing, top_line, widened};
use crate::{CodeView, LongLines, TO_THE_LAST_LINE};

fn set(view: &Entity<CodeView>, long_lines: LongLines, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, window, cx| view.set_long_lines(long_lines, window, cx));
    cx.run_until_parked();
}

/// How many rows the first line takes, and how far the lines can be scrolled sideways.
fn first_line(view: &Entity<CodeView>, cx: &mut VisualTestContext) -> (usize, Pixels) {
    let editor = editor(view, cx);
    editor.update(cx, |editor, cx| editor.set_scroll_offset(point(px(-300.0), px(0.0)), cx));
    cx.run_until_parked();
    let rows = cx.read_entity(&editor, |editor, _| editor.display_map().visible_wrap_row_count_for_buffer_line(0));
    (rows, cx.read_entity(view, CodeView::scrolled).x)
}

#[gpui_kit::test]
fn long_lines_run_on_until_they_re_wrapped_and_then_none_is_past_the_edge(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &widened(&numbered(3)));
    assert_eq!(first_line(&view, cx), (1, px(-300.0)), "a view runs its long lines on until it's told to wrap them");

    set(&view, LongLines::Wrap, cx);
    let (rows, sideways) = first_line(&view, cx);
    assert!(rows > 1, "{rows}");
    assert_eq!(sideways, px(0.0), "nothing to scroll sideways to");

    set(&view, LongLines::RunOn, cx);
    assert_eq!(first_line(&view, cx), (1, px(-300.0)));
}

/// Lines above the top of the view take more rows as the view narrows, and one each once they run on.
#[gpui_kit::test]
fn the_line_at_the_top_stays_as_wrapped_lines_take_more_rows_or_fewer(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &widened(&numbered(200)));
    set(&view, LongLines::Wrap, cx);
    let editor = editor(&view, cx);
    editor.update(cx, |editor, cx| {
        let line_height = f64::from(f32::from(editor.line_height().unwrap()));
        let row = editor.display_map().buffer_line_to_display_row_range(100).unwrap().start;
        editor.set_scroll_y_f64(-line_height * f64::from(u32::try_from(row).unwrap()), cx);
    });
    cx.run_until_parked();
    assert_eq!(top_line(&view, cx), 100);

    cx.simulate_resize(size(px(500.0), px(400.0)));
    cx.run_until_parked();
    assert_eq!(top_line(&view, cx), 100, "in a narrower view");

    set(&view, LongLines::RunOn, cx);
    assert_eq!(top_line(&view, cx), 100, "as they run on");

    set(&view, LongLines::Wrap, cx);
    assert_eq!(top_line(&view, cx), 100, "and as they wrap again");
}

/// A control is for its line, so it's beside the row the line's number is on.
#[gpui_kit::test]
fn a_wrapped_line_s_control_is_beside_its_first_row(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &widened(&numbered(3)));
    let placed: Rc<RefCell<Option<Bounds<Pixels>>>> = Rc::default();
    let control = placed.clone();
    view.update_in(cx, |view, window, cx| {
        view.set_long_lines(LongLines::Wrap, window, cx);
        let drawn = Rc::new(move |_, line, _, _: &mut gpui_kit::Window, _: &mut gpui_kit::App| {
            let control = control.clone();
            (line == 1).then(|| {
                // As tall as the room it's given.
                let placed = canvas(move |bounds, _, _| *control.borrow_mut() = Some(bounds), |_, (), _, _| {});
                placed.size_full().into_any_element()
            })
        });
        view.control_lines_with(drawn, cx);
    });
    cx.run_until_parked();

    let (line, line_height) =
        cx.read_entity(&editor(&view, cx), |editor, _| (editor.row_bounds(1).unwrap(), editor.line_height().unwrap()));
    let placed = placed.borrow().unwrap();
    assert!(line.size.height > line_height, "the line wraps: {line:?}");
    assert_eq!((placed.top(), placed.size.height), (line.top(), line_height));
}

/// As an editor moves through wrapped text: a row at a time, and to the ends of the row the caret is on.
#[gpui_kit::test]
fn on_a_wrapped_line_the_keys_move_by_its_rows(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &format!("first {}end\nsecond line\n", "word ".repeat(120)));
    view.update_in(cx, |view, window, cx| {
        view.set_editable(true, window, cx);
        view.set_long_lines(LongLines::Wrap, window, cx);
    });
    cx.run_until_parked();
    let editor = editor(&view, cx);
    let (line, rows) = cx.read_entity(&editor, |editor, _| {
        (editor.text().slice_line(0).len(), editor.display_map().visible_wrap_row_count_for_buffer_line(0))
    });
    assert!(rows > 2, "{rows}");
    let mut after = |keys: &str| {
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        cx.read_entity(&editor, |editor, _| editor.cursor())
    };

    let first_row = after("end");
    assert!(first_row > 0 && first_row < line, "End goes to the end of the first row: {first_row} of {line}");
    assert_eq!(after("home"), 0);
    assert_eq!(after("down"), first_row, "Down goes a row down the same line, to its start");
    assert_eq!(after("up"), 0);
    assert_eq!(after(TO_THE_LAST_LINE), line + 1 + "second line\n".len(), "the last line is still the text's last");
}
