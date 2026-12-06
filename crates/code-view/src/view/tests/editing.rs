use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::{AppContext as _, ClipboardItem, Entity, Focusable as _, TestAppContext, VisualTestContext};
use spec_link::spec;

use crate::testing::{editor, in_colour, numbered, showing_nothing};
use crate::{CodeView, CodeViewEvent, Colours, Lines, Replacement};

type Said = Rc<RefCell<Vec<CodeViewEvent>>>;

/// A view the person can type in, showing `lines`, with the keyboard on them in a window that's in front, and what it
/// says.
fn typing_in(cx: &mut TestAppContext, lines: Lines) -> (Entity<CodeView>, &mut VisualTestContext, Said) {
    let (view, cx) = showing_nothing(cx);
    let said = Said::default();
    let heard = said.clone();
    cx.update(|window, cx| {
        cx.subscribe(&view, move |_, event: &CodeViewEvent, _| heard.borrow_mut().push(*event)).detach();
        window.activate_window();
    });
    view.update_in(cx, |view, window, cx| {
        view.set_editable(true, window, cx);
        view.show(lines, window, cx);
        window.focus(&view.focus_handle(cx), cx);
    });
    cx.run_until_parked();
    draw(cx);
    (view, cx, said)
}

fn plain(text: &str) -> Lines {
    Lines::new(text.to_string(), Colours::Plain)
}

/// Where the keyboard went is told as the window is drawn.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn left(said: &Said) -> usize {
    said.borrow().iter().filter(|event| **event == CodeViewEvent::KeyboardLeft).count()
}

fn text(view: &Entity<CodeView>, cx: &VisualTestContext) -> String {
    cx.read_entity(view, |view, _| view.text()).to_string()
}

#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn typing_changes_the_text_draws_a_caret_and_says_so(cx: &mut TestAppContext) {
    let (view, cx, said) = typing_in(cx, plain("one\ntwo\n"));
    let editor = editor(&view, cx);
    let caret_drawn = cx.update(|window, cx| editor.read(cx).show_cursor(window, cx));

    cx.simulate_input("x");

    assert!(caret_drawn);
    assert_eq!(text(&view, cx), "xone\ntwo\n");
    assert_eq!(*said.borrow(), [CodeViewEvent::Edited]);
}

/// Moving to the find bar keeps the keyboard in the lines' view, and anywhere else, or the window going behind another,
/// takes it away.
#[gpui_kit::test]
#[spec("files/editing.md", "what-s-typed-is-saved-on-s-and-as-the-keyboard-leaves-the-lines")]
fn the_keyboard_leaving_is_said_but_not_for_the_find_bar(cx: &mut TestAppContext) {
    let (view, cx, said) = typing_in(cx, plain("one\n"));
    let elsewhere = cx.update(|_, cx| cx.focus_handle());

    view.update_in(cx, CodeView::find);
    draw(cx);
    assert_eq!(left(&said), 0, "the find bar is the lines'");
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    draw(cx);
    assert_eq!(left(&said), 1, "from the find bar to elsewhere");
    view.update_in(cx, CodeView::close_find);
    draw(cx);
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    draw(cx);
    assert_eq!(left(&said), 2, "from the lines to elsewhere");

    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx));
    draw(cx);
    cx.deactivate_window();

    assert_eq!(left(&said), 3, "the window went to the background");
}

/// The lines put in are what an agent changed, a line above the caret, and a line between what was typed and the
/// caret's line. What was typed undoes as if the agent's change had come first.
#[gpui_kit::test]
#[spec("files/merging.md", "only-the-lines-typed-are-saved-as-a-change-to-the-file-as-it-was-last-read")]
#[spec(
    "files/merging.md",
    "z-takes-back-what-was-typed-after-an-agent-s-change-too-as-far-back-as-the-first-thing-typed-that-the-change-touched"
)]
fn a_newer_text_goes_in_under_what_s_typed_keeping_the_caret_and_what_undoes(cx: &mut TestAppContext) {
    let (view, cx, said) = typing_in(cx, plain(&numbered(20)));
    let editor = editor(&view, cx);
    let at = numbered(15).len();
    editor.update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
    cx.simulate_input("A");
    let typed = text(&view, cx);
    let theirs = typed.replace("line 3\n", "line three\n").replace("line 10\n", "line ten\n");
    let caret = cx.read_entity(&editor, |editor, _| editor.cursor());

    let replacement = Replacement::between(&typed, theirs.clone());
    view.update_in(cx, |view, window, cx| view.put_in(replacement, window, cx));

    assert_eq!(text(&view, cx), theirs);
    assert_eq!(cx.read_entity(&editor, |editor, _| editor.cursor()), caret + "three".len() - 1 + "ten".len() - 2);
    assert_eq!(*said.borrow(), [CodeViewEvent::Edited], "only what was typed is said");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text(&view, cx), theirs.replace("Aline 15", "line 15"));
}

/// The file has CRLF endings but for one line, and no line break at its end.
#[gpui_kit::test]
#[spec(
    "files/editing.md",
    "the-file-keeps-its-line-endings-where-nothing-was-typed-and-a-line-break-typed-or-pasted-is-written-as-its-first-line-ends"
)]
fn a_line_break_typed_or_pasted_is_written_as_the_first_line_ends(cx: &mut TestAppContext) {
    let mixed = "one\r\ntwo\nthree";
    let (view, cx, _) = typing_in(cx, plain(mixed));
    cx.write_to_clipboard(ClipboardItem::new_string("x\ny".to_string()));

    cx.simulate_keystrokes("end enter");
    assert_eq!(text(&view, cx), "one\r\n\r\ntwo\nthree");
    cx.simulate_keystrokes("backspace");
    assert_eq!(text(&view, cx), mixed, "the whole line break goes");
    cx.simulate_keystrokes("secondary-v");

    assert_eq!(text(&view, cx), "onex\r\ny\r\ntwo\nthree");
}

/// Enter keeps the line's indentation, and steps in after an opening bracket, as the file indents.
#[gpui_kit::test]
#[spec(
    "files/editing.md",
    "the-file-keeps-its-line-endings-where-nothing-was-typed-and-a-line-break-typed-or-pasted-is-written-as-its-first-line-ends"
)]
fn tab_and_a_new_level_indent_as_the_file_does(cx: &mut TestAppContext) {
    for (indent, step) in [("    ", "    "), ("\t", "\t")] {
        let file = format!("fn a() {{\n{indent}b();\n}}\n");
        let (view, cx, _) = typing_in(cx, plain(&file));

        cx.simulate_keystrokes("end enter");
        assert_eq!(text(&view, cx), format!("fn a() {{\n{step}\n{indent}b();\n}}\n"), "a step in after the bracket");
        cx.simulate_keystrokes("down end enter tab");
        assert_eq!(text(&view, cx), format!("fn a() {{\n{step}\n{indent}b();\n{indent}{step}\n}}\n"));
        cx.simulate_input("(");
        assert!(text(&view, cx).contains(&format!("{step}(\n")), "a bracket typed is only itself");
    }
}

#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn what_s_typed_is_coloured(cx: &mut TestAppContext) {
    let (view, cx, _) = typing_in(cx, Lines::new("\n", Colours::Language("rust".into())));

    cx.simulate_input("fn main() {}");
    cx.run_until_parked();

    assert!(in_colour(&view, cx, "fn main() {}".len()));
}

/// Coloured just under 1 MB, then pasted past it, as a file opened over it shows plain.
#[gpui_kit::test]
#[spec("files/editing.md", "a-file-shown-as-lines-opens-ready-to-type-in-with-a-caret")]
fn a_file_typed_past_a_megabyte_goes_plain(cx: &mut TestAppContext) {
    let line = "fn main() {}\n";
    let under = line.repeat(crate::COLOURED_UP_TO / line.len());
    let (view, cx, _) = typing_in(cx, Lines::new(under.clone(), Colours::Language("rust".into())));
    assert!(in_colour(&view, cx, under.len()), "coloured under it");

    cx.write_to_clipboard(ClipboardItem::new_string(line.repeat(2)));
    cx.simulate_keystrokes("secondary-v");
    cx.run_until_parked();

    assert!(text(&view, cx).len() > crate::COLOURED_UP_TO);
    assert!(!in_colour(&view, cx, under.len()), "plain past it");
}
