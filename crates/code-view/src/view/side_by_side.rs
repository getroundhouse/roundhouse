use std::cell::RefCell;
use std::rc::Rc;

use std::cell::Cell;

use gpui_kit::base::input::RopeExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Focusable as _, IntoElement as _, Modifiers, Pixels, ScrollDelta, ScrollEvent,
    Styled as _, TestAppContext, VisualTestContext, canvas, div, point, px,
};
use spec_link::spec;

use crate::TO_THE_LAST_LINE;
use crate::testing::{numbered, widened};
use crate::{At, Between, CodeView, Colours, Feed, Height, Lines, Rows};

const OLD: &str = "fn old() {\n\tlet value = 1;\n}\n";
const NEW: &str = "fn new() {\n\tlet value = 2;\n\tvalue\n}\n";

fn showing<'a>(cx: &'a mut TestAppContext, old: &str, new: &str) -> (Entity<CodeView>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(cx);
    });
    let (pair, cx) = cx.add_window_view(CodeView::new);
    // Where the keyboard goes is told only in a window that's in front.
    cx.update(|window, _| window.activate_window());
    show(&pair, Lines::new(old.to_string(), Colours::Plain), Lines::new(new.to_string(), Colours::Plain), cx);
    (pair, cx)
}

fn show(pair: &Entity<CodeView>, old: Lines, new: Lines, cx: &mut VisualTestContext) {
    pair.update_in(cx, |pair, window, cx| pair.show_side_by_side(old, new, window, cx));
    cx.run_until_parked();
    draw(cx);
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// The old side's editor, then the new side's.
fn editors_of(pair: &CodeView) -> [gpui_kit::Entity<gpui_kit::base::input::EditorState>; 2] {
    [pair.sides[0].editor.clone(), pair.sides[1].editor.clone()]
}

fn focus(pair: &Entity<CodeView>, side: usize, cx: &mut VisualTestContext) {
    let editor = cx.read_entity(pair, |pair, _| pair.sides[side].editor.clone());
    cx.update(|window, cx| window.focus(&editor.focus_handle(cx), cx));
    // Where the keyboard went is told as the window is drawn.
    draw(cx);
}

fn selected(pair: &Entity<CodeView>, side: usize, cx: &VisualTestContext) -> String {
    cx.read_entity(pair, |pair, cx| pair.sides[side].editor.read(cx).selected_value().to_string())
}

/// How far each side is scrolled, down and sideways.
fn scrolled(pair: &Entity<CodeView>, cx: &mut VisualTestContext) -> [(Pixels, Pixels); 2] {
    draw(cx);
    cx.read_entity(pair, |pair, cx| {
        editors_of(pair).map(|editor| {
            let at = editor.read(cx).scroll_offset();
            (at.x, at.y)
        })
    })
}

/// A point over a side's lines.
fn over(pair: &Entity<CodeView>, side: usize, cx: &VisualTestContext) -> gpui_kit::Point<Pixels> {
    cx.read_entity(pair, |pair, cx| {
        let editor = pair.editors()[side].read(cx);
        editor.row_bounds(editor.visible_row_range().unwrap().start + 2).unwrap().center()
    })
}

/// A point over the old side, where it may have no lines.
fn left_of(pair: &Entity<CodeView>, cx: &VisualTestContext) -> gpui_kit::Point<Pixels> {
    let new = over(pair, 1, cx);
    cx.read_entity(pair, |pair, cx| {
        point(pair.editors()[1].read(cx).row_bounds(0).map_or(new.x, |row| row.left()) / 2., new.y)
    })
}

fn wheel(at: gpui_kit::Point<Pixels>, by: gpui_kit::Point<Pixels>, cx: &mut VisualTestContext) {
    let delta = ScrollDelta::Pixels(by);
    cx.simulate_event(ScrollEvent { position: at, delta, modifiers: Modifiers::default(), ..Default::default() });
    cx.run_until_parked();
}

#[gpui_kit::test]
#[spec("diff/lines.md", "side-by-side-what-s-selected-keeps-to-its-side")]
fn a_selection_keeps_to_its_side_and_a_copy_keeps_its_tabs(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, OLD, NEW);

    focus(&pair, 0, cx);
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(OLD));

    focus(&pair, 1, cx);
    assert_eq!(selected(&pair, 0, cx), "", "the old side's selection went as the new side took the keyboard");
    cx.simulate_keystrokes("secondary-a secondary-c");
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(NEW));
    assert_eq!(selected(&pair, 0, cx), "");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "f-opens-the-find-bar-over-a-diff-one-bar-over-both-sides")]
fn one_find_steps_through_both_sides_down_the_lines_and_the_old_side_first(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, OLD, NEW);
    let says = |cx: &VisualTestContext| cx.read_entity(&pair, CodeView::find_says);
    let current = |cx: &VisualTestContext| {
        cx.read_entity(&pair, |pair, cx| {
            editors_of(pair).map(|editor| editor.read(cx).search_session().matcher.current())
        })
    };
    pair.update_in(cx, CodeView::find);
    cx.simulate_input("value");
    cx.run_until_parked();

    assert_eq!(says(cx).as_deref(), Some("1 of 3"));
    assert_eq!(current(cx), [Some(0), None], "line 2's on the old side first");
    cx.simulate_keystrokes("enter");
    assert_eq!((says(cx).as_deref(), current(cx)), (Some("2 of 3"), [None, Some(0)]), "then line 2's on the new");
    cx.simulate_keystrokes("enter");
    assert_eq!((says(cx).as_deref(), current(cx)), (Some("3 of 3"), [None, Some(1)]), "then line 3's");
    cx.simulate_keystrokes("enter");
    assert_eq!(current(cx), [Some(0), None], "round to the first");
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(current(cx), [None, Some(1)], "and back");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "side-by-side-the-two-sides-scroll-as-one-down-and-sideways-by-the-wheel-over-either")]
fn the_wheel_over_either_side_scrolls_both_down_and_sideways(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, &widened(&numbered(300)), &widened(&numbered(300)));

    wheel(over(&pair, 0, cx), point(px(0.), px(-200.)), cx);
    let [old, new] = scrolled(&pair, cx);
    assert!(old.1 < px(0.), "the old side scrolled down: {old:?}");
    assert_eq!(new, old, "and the new side with it");

    wheel(over(&pair, 1, cx), point(px(-120.), px(0.)), cx);
    let [old, new] = scrolled(&pair, cx);
    assert!(new.0 < px(0.), "the new side scrolled sideways: {new:?}");
    assert_eq!(old, new, "and the old side with it");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "side-by-side-the-two-sides-scroll-as-one-down-and-sideways-by-the-wheel-over-either")]
fn both_sides_scroll_sideways_over_the_width_of_the_wider(cx: &mut TestAppContext) {
    let wide = widened(&numbered(100));
    let (pair, cx) = showing(cx, &numbered(100), &wide);

    wheel(over(&pair, 0, cx), point(px(-300.), px(0.)), cx);
    let [old, new] = scrolled(&pair, cx);
    assert_eq!(old.0, px(-300.), "the old side's short lines went past their end, as the new side's long ones");
    assert_eq!(new, old);
}

#[gpui_kit::test]
#[spec("diff/lines.md", "a-comment-and-the-box-a-comment-is-written-in-are-as-tall-as-what-s-in-them-in-whole-lines")]
fn a_row_both_sides_keep_room_for_is_drawn_once_across_both(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, "", "");
    let placed: Rc<RefCell<Vec<Bounds<Pixels>>>> = Rc::default();
    let drawn = placed.clone();
    pair.update(cx, |pair, cx| {
        pair.draw_rows_with(
            Rc::new(move |_, _, _, _| {
                let drawn = drawn.clone();
                canvas(move |bounds, _, _| drawn.borrow_mut().push(bounds), |_, (), _, _| {}).into_any_element()
            }),
            cx,
        );
    });
    let feed = || Feed {
        between: vec![Between { at: At::Below(1), rows: Rows::Drawn { key: 7, height: Height::Lines(2) } }],
        ..Feed::default()
    };
    let lines = |text: &str| Lines::new(text.to_string(), Colours::Plain).with_feed(feed());
    show(&pair, lines(OLD), lines(NEW), cx);
    placed.borrow_mut().clear();
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let sides = cx.read_entity(&pair, |pair, cx| editors_of(pair).map(|editor| editor.read(cx).row_bounds(0).unwrap()));
    let placed = placed.borrow();
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert_eq!(placed[0].left(), sides[0].left());
    assert!(placed[0].right() >= sides[1].right() - px(1.), "{placed:?} across {sides:?}");
}

#[gpui_kit::test]
#[spec("diff/lines.md", "side-by-side-the-two-sides-scroll-as-one-down-and-sideways-by-the-wheel-over-either")]
fn the_wheel_over_the_side_at_its_end_still_scrolls_the_other(cx: &mut TestAppContext) {
    let wide = widened(&numbered(100));
    let (pair, cx) = showing(cx, "", &wide);

    wheel(over(&pair, 1, cx), point(px(0.), px(-200.)), cx);
    wheel(left_of(&pair, cx), point(px(-120.), px(0.)), cx);

    let [_, new] = scrolled(&pair, cx);
    assert_eq!(new.0, px(-120.), "the new side scrolled sideways under the wheel over the empty old side");
}

#[gpui_kit::test]
fn an_empty_side_shown_again_keeps_its_place(cx: &mut TestAppContext) {
    let filler = |rows: Vec<Between>| {
        Lines::new(String::new(), Colours::Plain).with_feed(Feed { between: rows, ..Feed::default() })
    };
    let fill = Between { at: At::Below(0), rows: Rows::Filler(299) };
    let draft = Between { at: At::Below(150), rows: Rows::Drawn { key: 1, height: Height::Lines(2) } };
    let (pair, cx) = showing(cx, "", "");
    show(&pair, filler(vec![fill.clone()]), Lines::new(numbered(300).trim_end().to_string(), Colours::Plain), cx);
    wheel(over(&pair, 1, cx), point(px(0.), px(-2000.)), cx);
    let before = scrolled(&pair, cx);
    assert!(before[0].1 < px(0.), "{before:?}");

    let new = numbered(300).trim_end().to_string();
    let new = Lines::new(new, Colours::Plain).with_feed(Feed { between: vec![draft.clone()], ..Feed::default() });
    let draft_on_old = Between { at: At::Below(0), rows: Rows::Filler(150) };
    show(
        &pair,
        filler(vec![
            draft_on_old,
            Between { at: At::Below(0), ..draft },
            Between { at: At::Below(0), rows: Rows::Filler(149) },
        ]),
        new,
        cx,
    );

    assert_eq!(scrolled(&pair, cx), before);
}

#[gpui_kit::test]
#[spec("diff/lines.md", "the-match-shown-stays-the-one-it-was-as-lines-open-above-it-or-as-the-diff-is-read-again")]
fn the_match_shown_stays_as_lines_open_above_it(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, OLD, NEW);
    let current = |cx: &VisualTestContext| {
        cx.read_entity(&pair, |pair, cx| {
            let found = pair.find_says(cx);
            let ranges = editors_of(pair).map(|editor| {
                let editor = editor.read(cx);
                let matcher = &editor.search_session().matcher;
                matcher
                    .current()
                    .map(|ix| editor.text().slice(matcher.matched_ranges()[ix].start..editor.text().len()).to_string())
            });
            (found, ranges)
        })
    };
    pair.update_in(cx, CodeView::find);
    cx.simulate_input("value");
    cx.simulate_keystrokes("enter enter");
    cx.run_until_parked();
    let before = current(cx);
    assert_eq!(before.0.as_deref(), Some("3 of 3"));

    let opened = format!("value opened\n{NEW}");
    show(&pair, Lines::new(format!("value opened\n{OLD}"), Colours::Plain), Lines::new(opened, Colours::Plain), cx);

    let after = current(cx);
    assert_eq!(after.0.as_deref(), Some("5 of 5"), "the same match, now after two more");
    assert_eq!(after.1, before.1);
}

/// Each line's key, its number, as a host tells its lines apart.
fn keyed(text: &str, feed: Feed) -> Lines {
    let keys = (0..text.lines().count().max(1) as u64).collect();
    Lines::new(text.trim_end().to_string(), Colours::Plain).with_feed(Feed { keys, ..feed })
}

fn ys(pair: &Entity<CodeView>, cx: &mut VisualTestContext) -> [Pixels; 2] {
    scrolled(pair, cx).map(|(_, y)| y)
}

/// An added file's old side is all filler, and a row above the top of the view that grows, as a comment measured
/// again at another width does, moves the new side's lines to keep the top line in place. The old side goes with it.
#[gpui_kit::test]
fn the_sides_stay_level_as_a_row_above_the_view_grows(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, "", "");
    let tall = Rc::new(Cell::new(px(50.)));
    let drawing = tall.clone();
    pair.update(cx, |pair, cx| {
        pair.draw_rows_with(Rc::new(move |_, _, _, _| div().w_full().h(drawing.get()).into_any_element()), cx);
    });
    let comment = Rows::Drawn { key: 7, height: Height::Content };
    let old = Feed {
        between: vec![
            Between { at: At::Below(0), rows: Rows::Filler(10) },
            Between { at: At::Below(0), rows: comment },
            Between { at: At::Below(0), rows: Rows::Filler(89) },
        ],
        ..Feed::default()
    };
    let new = Feed { between: vec![Between { at: At::Below(10), rows: comment }], ..Feed::default() };
    let old = Lines::new(String::new(), Colours::Plain).with_feed(old);
    show(&pair, old, Lines::new(numbered(100).trim_end().to_string(), Colours::Plain).with_feed(new), cx);
    let at = over(&pair, 1, cx);
    wheel(at, point(px(0.), px(-600.)), cx);
    draw(cx);
    let [old_y, new_y] = ys(&pair, cx);
    assert!(new_y < px(-500.) && old_y == new_y, "{old_y:?} {new_y:?}");

    tall.set(px(130.));
    pair.update(cx, |pair, cx| pair.measure_again(7, cx));
    draw(cx);

    let [old_y, moved] = ys(&pair, cx);
    assert_eq!(moved, new_y - px(80.), "the new side kept its top line");
    assert_eq!(old_y, moved, "the old side with it");
}

/// The other side goes where one went, in the same frame, by the caret and by a match shown, which scroll it as it
/// lays out, rather than before the frame, as the wheel and a scrollbar do.
#[gpui_kit::test]
fn the_other_side_follows_the_caret_and_a_match(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, &numbered(200), &format!("{}only on the new side\n", numbered(200)));
    focus(&pair, 0, cx);
    cx.simulate_keystrokes(TO_THE_LAST_LINE);
    draw(cx);
    let [old_y, new_y] = ys(&pair, cx);
    assert!(old_y < px(-1000.) && old_y == new_y, "by the caret: {old_y:?} {new_y:?}");

    pair.update_in(cx, CodeView::find);
    cx.simulate_input("line 3");
    draw(cx);
    let [old_y, new_y] = ys(&pair, cx);
    assert!(old_y > px(-1000.) && old_y == new_y, "to a match: {old_y:?} {new_y:?}");

    // The match is on the side without the keyboard, which leads this time.
    pair.update_in(cx, CodeView::find);
    cx.simulate_input("only on the new");
    draw(cx);
    let [old_y, new_y] = ys(&pair, cx);
    assert!(old_y < px(-1000.) && old_y == new_y, "to a match on the other side: {old_y:?} {new_y:?}");
}

/// Lines a host tells apart keep the line at the top of the view as they go from one side to two and back.
#[gpui_kit::test]
fn the_line_at_the_top_stays_as_one_side_becomes_two_and_one_again(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(cx);
    });
    let (view, cx) = cx.add_window_view(CodeView::new);
    let text = numbered(200);
    view.update_in(cx, |view, window, cx| view.show(keyed(&text, Feed::default()), window, cx));
    draw(cx);
    let at = over(&view, 0, cx);
    wheel(at, point(px(0.), px(-1000.)), cx);
    draw(cx);
    let top = crate::testing::top_line(&view, cx);
    assert!(top > 40, "{top}");

    // The new side has every other line, and the old side the rest, each keyed as in one column.
    let lines = text.trim_end().lines().collect::<Vec<_>>();
    let side = |parity: usize| {
        let picked: Vec<(u64, &str)> =
            (0..lines.len()).filter(|n| n % 2 == parity).map(|n| (n as u64, lines[n])).collect();
        let text = picked.iter().map(|(_, line)| *line).collect::<Vec<_>>().join("\n");
        Lines::new(text, Colours::Plain)
            .with_feed(Feed { keys: picked.iter().map(|(key, _)| *key).collect(), ..Feed::default() })
    };
    let even = top % 2;
    view.update_in(cx, |view, window, cx| view.show_side_by_side(side(even), side(1 - even), window, cx));
    draw(cx);
    let first = cx.read_entity(&view, |view, cx| {
        let editor = view.sides[0].editor.read(cx);
        let row = editor.visible_row_range().unwrap().start;
        editor.text().slice_line(row).to_string()
    });
    assert_eq!(first, lines[top], "the old side's top is the line that was at the top");

    view.update_in(cx, |view, window, cx| view.show(keyed(&text, Feed::default()), window, cx));
    draw(cx);
    assert_eq!(crate::testing::top_line(&view, cx), top, "and one side again");
}
