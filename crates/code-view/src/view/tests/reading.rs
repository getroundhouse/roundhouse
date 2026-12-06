use gpui_kit::{AppContext as _, ClipboardItem, TestAppContext, VisualTestContext};
use spec_link::spec;

use crate::testing::{
    caret_line, editor, in_colour, in_view, numbered, showing, showing_lines, showing_nothing, top_line,
};
use crate::{CodeView, Colours, Lines, TO_THE_FIRST_LINE, TO_THE_LAST_LINE};

const TABBED: &str = "fn main() {\n\tlet x = 1;\n}\n";

#[gpui_kit::test]
#[spec("files/lines.md", "the-lines-select-as-an-editor-s-do-and-c-copies-what-s-selected-tabs-and-all")]
fn cmd_a_and_cmd_c_copy_every_line_with_its_tabs(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, TABBED);

    cx.simulate_keystrokes("secondary-a secondary-c");

    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(TABBED));
    assert_eq!(cx.read_entity(&view, CodeView::selected), TABBED);
}

#[gpui_kit::test]
#[spec(
    "files/lines.md",
    "lines-that-can-t-be-typed-in-show-no-caret-and-typing-pasting-and-cutting-change-nothing-in-them"
)]
fn typing_pasting_and_cutting_change_nothing(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, TABBED);
    cx.write_to_clipboard(ClipboardItem::new_string("pasted".into()));

    cx.simulate_input("typed");
    cx.simulate_keystrokes("enter backspace tab secondary-v secondary-a secondary-x delete");

    assert_eq!(cx.read_entity(&view, |view, _| view.text()), TABBED);
}

/// The window is active and the lines have the keyboard, as a caret is drawn only then.
#[gpui_kit::test]
#[spec(
    "files/lines.md",
    "lines-that-can-t-be-typed-in-show-no-caret-and-typing-pasting-and-cutting-change-nothing-in-them"
)]
fn lines_that_can_t_be_edited_draw_no_caret_and_still_select_from_it(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, TABBED);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let editor = editor(&view, cx);
    let caret_drawn = |cx: &mut VisualTestContext| cx.update(|window, cx| editor.read(cx).show_cursor(window, cx));
    assert!(cx.update(|window, cx| view.read(cx).has_the_keyboard(window, cx)));

    assert!(!caret_drawn(cx));
    cx.simulate_keystrokes("shift-right shift-right");
    assert_eq!(cx.read_entity(&view, CodeView::selected), "fn");
    assert!(!caret_drawn(cx), "nor as it selects");
}

#[gpui_kit::test]
#[spec("files/lines.md", "the-keys-move-a-caret-through-the-lines-as-an-editor-s-do-and-the-view-follows-it")]
fn the_keys_move_the_caret_and_the_view_follows_it(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));

    cx.simulate_keystrokes("down down");
    assert_eq!(caret_line(&view, cx), 2);
    cx.simulate_keystrokes("pagedown");
    let paged = caret_line(&view, cx);
    assert!(paged > 10, "Page Down moved a screen, to line {paged}");

    cx.simulate_keystrokes(TO_THE_LAST_LINE);
    cx.run_until_parked();
    assert_eq!(caret_line(&view, cx), 200);
    assert!(in_view(&view, cx).contains(&200), "the view followed the caret to the end");

    cx.simulate_keystrokes(TO_THE_FIRST_LINE);
    cx.simulate_keystrokes("shift-down shift-down");
    cx.run_until_parked();
    assert_eq!(top_line(&view, cx), 0, "the view followed the caret back to the start");
    assert_eq!(cx.read_entity(&view, CodeView::selected), "line 0\nline 1\n");
}

#[gpui_kit::test]
#[spec("files/lines.md", "what-s-selected-stays-selected-when-the-file-is-read-again")]
fn what_s_selected_and_the_line_at_the_top_stay_as_the_file_is_read_again(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &numbered(200));
    let editor = editor(&view, cx);
    let line_height = cx.read_entity(&editor, |editor, _| f64::from(f32::from(editor.line_height().unwrap())));
    editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-line_height * 100., cx));
    let selected = "line 120\nline 121\n";
    let start = numbered(120).len();
    editor.update(cx, |editor, cx| editor.set_selected_range(start..start + selected.len(), cx));
    cx.run_until_parked();
    let top = top_line(&view, cx);

    assert_eq!(top, 100);
    // Lines put in at the start, just above the line at the top and just above what's selected, and one changed.
    let again = format!("// added\n// above\n{}", numbered(200))
        .replace("line 100\n", "just above the top\nline 100\n")
        .replace("line 120\n", "just above the selection\nline 120\n")
        .replace("line 150\n", "line 150 changed\n");
    view.update_in(cx, |view, window, cx| view.show(Lines::new(again.clone(), Colours::Plain), window, cx));
    cx.run_until_parked();

    assert_eq!(cx.read_entity(&view, |view, _| view.text()), again);
    assert_eq!(cx.read_entity(&view, CodeView::selected), selected, "the line just above isn't selected");
    assert_eq!(top_line(&view, cx), top + 3, "line 100 is still at the top, below the three put in above it");
}

/// The colours stay with the text they're on as it changes, until the changed text's are worked out.
#[gpui_kit::test]
#[spec("files/lines.md", "its-lines-are-numbered-and-highlighted-for-its-language", unconfirmed)]
fn a_file_s_colours_move_with_its_text_as_it_s_changed(cx: &mut TestAppContext) {
    let text = "fn main() {}\n";
    let (view, cx) = showing_lines(cx, Lines::new(text, Colours::Language("rust".into())));
    let before = cx.read_entity(&view, |view, _| view.sides[0].coloured.borrow().styles(&(0..text.len())));
    let editor = editor(&view, cx);

    editor.update_in(cx, |editor, window, cx| editor.apply_edits(&[(0..0, "\n\n".to_string())], window, cx));

    let after = cx.read_entity(&view, |view, _| view.sides[0].coloured.borrow().styles(&(2..text.len() + 2)));
    let moved: Vec<_> = before.into_iter().map(|(range, style)| (range.start + 2..range.end + 2, style)).collect();
    assert_eq!(after, moved, "the editor's highlighter moved them");
}

#[gpui_kit::test]
#[spec("files/lines.md", "the-lines-select-as-an-editor-s-do-and-c-copies-what-s-selected-tabs-and-all")]
fn a_file_with_windows_line_endings_keeps_them_in_what_s_copied(cx: &mut TestAppContext) {
    let crlf = "fn main() {}\r\nlet x = 1;\r\n";
    let (view, cx) = showing(cx, crlf);

    cx.simulate_keystrokes("shift-down");
    assert_eq!(cx.read_entity(&view, CodeView::selected), "fn main() {}\r\n", "a line, with its ending");
    cx.simulate_keystrokes(TO_THE_LAST_LINE);
    assert_eq!(caret_line(&view, cx), 2, "two lines and the empty one after them, as with Unix line endings");
    cx.simulate_keystrokes("secondary-a secondary-c");

    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(crlf));
    assert_eq!(cx.read_entity(&view, |view, _| view.text()), crlf);
}

#[gpui_kit::test]
#[spec("files/lines.md", "its-lines-are-numbered-and-highlighted-for-its-language", unconfirmed)]
fn a_small_file_is_in_colour_from_its_first_frame(cx: &mut TestAppContext) {
    let small = "fn main() {}\n";
    let (view, cx) = showing_nothing(cx);

    let coloured = view.update_in(cx, |view, window, cx| {
        view.show(Lines::new(small, Colours::Language("rust".into())), window, cx);
        view.sides[0].coloured.borrow().styles(&(0..small.len())).iter().any(|(_, style)| style.color.is_some())
    });

    assert!(coloured, "coloured as it's shown, before a frame is drawn");
}

#[gpui_kit::test]
#[spec("files/lines.md", "its-lines-are-numbered-and-highlighted-for-its-language", unconfirmed)]
fn a_big_file_shows_plain_at_once_and_in_colour_once_it_s_coloured(cx: &mut TestAppContext) {
    let big = "fn main() {}\n".repeat(10_000);
    let (view, cx) = showing_nothing(cx);

    view.update_in(cx, |view, window, cx| {
        view.show(Lines::new(big.clone(), Colours::Language("rust".into())), window, cx);
    });
    assert_eq!(cx.read_entity(&view, |view, _| view.text()), big, "shown at once");
    assert!(!in_colour(&view, cx, big.len()), "plain until its colours are worked out");
    cx.run_until_parked();

    assert!(in_colour(&view, cx, big.len()));
}

#[gpui_kit::test]
#[spec("files/lines.md", "its-lines-are-numbered-and-highlighted-for-its-language", unconfirmed)]
fn a_file_over_a_megabyte_stays_plain(cx: &mut TestAppContext) {
    let huge = "fn main() {}\n".repeat(crate::COLOURED_UP_TO / 12);
    let (view, cx) = showing_lines(cx, Lines::new(huge.clone(), Colours::Language("rust".into())));

    assert!(!in_colour(&view, cx, huge.len()));
}
