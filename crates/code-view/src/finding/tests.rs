use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};
use spec_link::spec;

use crate::CodeView;
use crate::testing::{editor, in_view, numbered, showing, top_line};

/// Three matches of `value`, in any case, one far below the rest.
fn three_values() -> String {
    format!("let value = 1;\nlet Value = 2;\n{}VALUE\n", numbered(200))
}

fn says(view: &Entity<CodeView>, cx: &VisualTestContext) -> Option<String> {
    cx.read_entity(view, CodeView::find_says)
}

fn find(view: &Entity<CodeView>, cx: &mut VisualTestContext) {
    view.update_in(cx, CodeView::find);
    cx.run_until_parked();
}

fn bar_selected(view: &Entity<CodeView>, cx: &VisualTestContext) -> String {
    cx.read_entity(view, |view, cx| view.finding.as_ref().unwrap().field.read(cx).selected_value().to_string())
}

#[gpui_kit::test]
#[spec("files/lines.md", "f-opens-the-chat-s-find-bar-at-the-top-right-of-the-lines-over-them")]
fn find_opens_the_bar_and_again_selects_what_s_in_it(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());

    find(&view, cx);
    assert_eq!(says(&view, cx).as_deref(), Some(""), "open, with nothing looked for yet");
    cx.simulate_input("value");
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx));
    find(&view, cx);

    assert_eq!(bar_selected(&view, cx), "value", "what's typed next replaces it");
}

#[gpui_kit::test]
#[spec("files/lines.md", "what-s-typed-is-looked-for-as-it-s-typed-as-plain-text-ignoring-case")]
fn what_s_typed_is_found_at_once_in_any_case_and_every_match_counted(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);

    cx.simulate_input("val");
    assert_eq!(says(&view, cx).as_deref(), Some("1 of 3"), "found with no pause");
    cx.simulate_input("ue.");
    assert_eq!(says(&view, cx).as_deref(), Some("No matches"));
}

#[gpui_kit::test]
#[spec("files/lines.md", "what-s-typed-is-looked-for-as-it-s-typed-as-plain-text-ignoring-case")]
fn the_first_match_shown_is_the_first_at_or_below_the_top_of_the_view(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    let editor = editor(&view, cx);
    let line_height = cx.read_entity(&editor, |editor, _| f64::from(f32::from(editor.line_height().unwrap())));
    editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-line_height * 50., cx));
    cx.run_until_parked();
    find(&view, cx);

    cx.simulate_input("value");
    cx.run_until_parked();

    assert_eq!(says(&view, cx).as_deref(), Some("3 of 3"));
    assert!(in_view(&view, cx).contains(&202), "scrolled to the match, on the last line");
}

#[gpui_kit::test]
#[spec(
    "files/lines.md",
    "enter-or-g-goes-to-the-next-match-and-enter-or-g-to-the-one-before-round-from-the-last-to-the-first"
)]
fn enter_steps_through_the_matches_round_and_shift_enter_back(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);
    cx.simulate_input("value");

    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    assert_eq!(says(&view, cx).as_deref(), Some("3 of 3"));
    assert!(in_view(&view, cx).contains(&202), "scrolled to the match, on the last line");

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(says(&view, cx).as_deref(), Some("1 of 3"), "round from the last to the first");
    assert_eq!(top_line(&view, cx), 0);

    cx.simulate_keystrokes("shift-enter");
    assert_eq!(says(&view, cx).as_deref(), Some("3 of 3"), "and back");
}

#[gpui_kit::test]
#[spec("files/lines.md", "escape-or-the-bar-s-close-button-closes-it")]
fn escape_closes_the_bar_and_gives_the_keyboard_back_to_the_lines(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);
    cx.simulate_input("value");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert_eq!(says(&view, cx), None);
    let editor = editor(&view, cx);
    assert!(!cx.read_entity(&editor, |editor, _| editor.search_session().is_active()), "the matches stop showing");
    assert!(cx.update(|window, cx| view.read(cx).focus_handle(cx).is_focused(window)));
}

#[gpui_kit::test]
#[spec("files/lines.md", "escape-or-the-bar-s-close-button-closes-it")]
fn the_close_button_closes_the_bar(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);

    cx.update(|window, cx| window.click("find-close", cx));

    assert_eq!(says(&view, cx), None);
}

#[gpui_kit::test]
#[spec("files/lines.md", "escape-or-the-bar-s-close-button-closes-it")]
fn escape_with_the_keyboard_in_the_lines_closes_the_bar_too(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);
    cx.simulate_input("value");
    view.update_in(cx, |view, window, cx| window.focus(&view.focus_handle(cx), cx));

    cx.simulate_keystrokes("escape");

    assert_eq!(says(&view, cx), None);
}

/// What was looked for before goes with the bar, as the chat's does, so it's neither counted nor stepped through.
#[gpui_kit::test]
#[spec("files/lines.md", "f-opens-the-chat-s-find-bar-at-the-top-right-of-the-lines-over-them")]
fn the_bar_opens_again_empty_after_it_s_closed(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);
    cx.simulate_input("value");
    cx.update(|window, cx| window.click("find-close", cx));

    find(&view, cx);

    assert_eq!(says(&view, cx).as_deref(), Some(""));
    cx.simulate_keystrokes("enter");
    assert_eq!(says(&view, cx).as_deref(), Some(""), "nothing to step to");
}

/// The bar covers the top of the lines, so they get room above the first, and a match there shows below it.
#[gpui_kit::test]
#[spec("files/lines.md", "what-s-typed-is-looked-for-as-it-s-typed-as-plain-text-ignoring-case")]
fn a_match_on_the_first_line_shows_below_the_bar(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    find(&view, cx);

    cx.simulate_input("value");
    cx.run_until_parked();

    let first = cx.read_entity(&editor(&view, cx), |editor, _| editor.row_bounds(0)).unwrap();
    assert!(first.top() >= look::FindBar::bottom(), "{first:?}");
}

#[gpui_kit::test]
#[spec("files/lines.md", "f-opens-the-chat-s-find-bar-at-the-top-right-of-the-lines-over-them")]
fn the_lines_stay_where_they_are_as_the_bar_opens_and_closes(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, &three_values());
    let editor = editor(&view, cx);
    let line_height = cx.read_entity(&editor, |editor, _| f64::from(f32::from(editor.line_height().unwrap())));
    editor.update(cx, |editor, cx| editor.set_scroll_y_f64(-line_height * 50., cx));
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext| cx.read_entity(&editor, |editor, _| editor.row_bounds(60).unwrap().top());
    let before = at(cx);

    find(&view, cx);
    assert_eq!(at(cx), before, "as it opens");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(at(cx), before, "as it closes");
}
