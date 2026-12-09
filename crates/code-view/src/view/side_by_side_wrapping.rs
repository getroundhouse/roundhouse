use std::fmt::Write as _;

use gpui_kit::{AppContext as _, Entity, Pixels, TestAppContext, VisualTestContext, point, px, size};

use super::side_by_side::{draw, editors_of, show, showing, wheel};
use crate::{At, Between, CodeView, Colours, Feed, Lines, LongLines, Rows, Tint};

/// `count` lines, each `long` of them one that wraps to several rows in half a window.
fn lines(count: usize, long: impl Fn(usize) -> bool) -> String {
    let more = "word ".repeat(60);
    (0..count).fold(String::new(), |mut text, n| {
        _ = writeln!(text, "line {n} {}", if long(n) { &more } else { "" });
        text
    })
}

fn plain(text: &str) -> Lines {
    Lines::new(text.trim_end().to_string(), Colours::Plain)
}

fn wrap(pair: &Entity<CodeView>, long_lines: LongLines, cx: &mut VisualTestContext) {
    pair.update_in(cx, |pair, window, cx| pair.set_long_lines(long_lines, window, cx));
}

/// Draws until nothing asks for another frame, as a side first laid out is made level in the frame after.
fn settle(cx: &mut VisualTestContext) {
    draw(cx);
    while cx.update(gpui_kit::Window::simulate_next_frame) > 0 {
        draw(cx);
    }
}

/// Where each side's line is, from its top to under its last row, for each pair of `pairs` in view on both sides, and
/// how many rows each side has.
fn levels(
    pair: &Entity<CodeView>,
    pairs: impl Iterator<Item = (usize, usize)>,
    cx: &VisualTestContext,
) -> (Vec<[Pixels; 2]>, [usize; 2]) {
    cx.read_entity(pair, |pair, cx| {
        let [old, new] = editors_of(pair).map(|editor| editor.read(cx));
        let tops = pairs.filter_map(|(old_line, new_line)| {
            Some([old.row_bounds(old_line)?.top(), new.row_bounds(new_line)?.top()])
        });
        (tops.collect(), [old, new].map(|editor| editor.display_map().display_row_count()))
    })
}

fn assert_level(
    pair: &Entity<CodeView>,
    pairs: impl Iterator<Item = (usize, usize)>,
    cx: &VisualTestContext,
    when: &str,
) {
    let (tops, rows) = levels(pair, pairs, cx);
    assert!(tops.len() > 2, "{when}: {tops:?}");
    for [old, new] in tops {
        assert_eq!(old, new, "{when}");
    }
    assert_eq!(rows[0], rows[1], "{when}");
}

fn top_lines(pair: &Entity<CodeView>, cx: &VisualTestContext) -> [usize; 2] {
    cx.read_entity(pair, |pair, cx| editors_of(pair).map(|editor| editor.read(cx).visible_row_range().unwrap().start))
}

/// Each side wraps the long lines it has, and a line beside a longer one has blank rows under it, so the next pair
/// starts level. The sides are level in the frame their width changes, with the line at the top still there.
#[gpui_kit::test]
fn paired_lines_stay_level_as_each_side_wraps_at_any_width(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, "", "");
    wrap(&pair, LongLines::Wrap, cx);
    show(&pair, plain(&lines(60, |n| n % 2 == 0)), plain(&lines(60, |n| n % 3 == 0)), cx);
    settle(cx);
    let wrapped = cx.read_entity(&pair, |pair, cx| {
        editors_of(pair).map(|editor| editor.read(cx).display_map().visible_wrap_row_count_for_buffer_line(0))
    });
    assert!(wrapped[0] > 1 && wrapped[1] > 1, "{wrapped:?}");
    assert_level(&pair, (0..60).map(|n| (n, n)), cx, "as first shown");

    let at = cx.read_entity(&pair, |pair, cx| editors_of(pair)[1].read(cx).row_bounds(0).unwrap().center());
    wheel(at, point(px(0.0), px(-900.0)), cx);
    settle(cx);
    let top = top_lines(&pair, cx);
    assert!(top[0] > 5 && top[0] == top[1], "{top:?}");
    assert_level(&pair, (0..60).map(|n| (n, n)), cx, "scrolled");

    let wide = cx.update(|window, _| window.viewport_size());
    for narrower in (1..=40_u16).chain([41, 143, 300]) {
        // Which draws it once.
        cx.simulate_resize(size(wide.width - px(f32::from(narrower)), wide.height));

        assert_level(&pair, (0..60).map(|n| (n, n)), cx, &format!("{narrower}px narrower"));
        assert_eq!(top_lines(&pair, cx), top, "{narrower}px narrower");
    }
}

/// Filler standing in for lines the other side has takes as many rows as they do.
#[gpui_kit::test]
fn filler_is_as_many_rows_as_the_lines_beside_it_take(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, "", "");
    wrap(&pair, LongLines::Wrap, cx);
    let old = Feed { between: vec![Between { at: At::Below(0), rows: Rows::Filler(2) }], ..Feed::default() };
    show(&pair, plain(&lines(3, |_| false)).with_feed(old), plain(&lines(5, |n| n == 1 || n == 2)), cx);
    settle(cx);

    let rows = cx.read_entity(&pair, |pair, cx| editors_of(pair)[0].read(cx).display_map().display_row_count());
    assert!(rows > 5, "the old side's two filler rows are more now: {rows}");
    assert_level(&pair, [(0, 0), (1, 3), (2, 4)].into_iter(), cx, "wrapped");

    // An added file's old side is one empty line, drawn as filler, standing in for the first row, and filler for
    // the rest.
    let stand_in = Feed {
        tints: vec![(0, Tint::Filler)],
        between: vec![Between { at: At::Below(0), rows: Rows::Filler(4) }],
        ..Feed::default()
    };
    show(&pair, plain("").with_feed(stand_in), plain(&lines(5, |n| n == 0 || n == 2)), cx);

    let (_, rows) = levels(&pair, [(0, 0)].into_iter(), cx);
    assert!(rows[0] > 5 && rows[0] == rows[1], "a side with no lines is as long as the other: {rows:?}");
}

/// Wrapping switched on and off makes the sides level in the frame it's switched, with the line at the top still
/// there.
#[gpui_kit::test]
fn the_sides_are_level_in_the_frame_long_lines_start_to_wrap_and_to_run_on(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, &lines(60, |n| n % 2 == 0), &lines(60, |n| n % 3 == 0));
    settle(cx);
    let at = cx.read_entity(&pair, |pair, cx| editors_of(pair)[1].read(cx).row_bounds(0).unwrap().center());
    wheel(at, point(px(0.0), px(-400.0)), cx);
    settle(cx);
    let top = top_lines(&pair, cx);
    assert!(top[0] > 5 && top[0] == top[1], "{top:?}");

    for (long_lines, when) in [(LongLines::Wrap, "wrapped"), (LongLines::RunOn, "run on"), (LongLines::Wrap, "again")] {
        wrap(&pair, long_lines, cx);
        draw(cx);

        assert_level(&pair, (0..60).map(|n| (n, n)), cx, when);
        assert_eq!(top_lines(&pair, cx), top, "{when}");
    }
}

/// One side's text changing alone, as a line of it comes to take more rows, has the other side make room beside it.
#[gpui_kit::test]
fn a_line_that_comes_to_wrap_on_one_side_has_rows_made_for_it_on_the_other(cx: &mut TestAppContext) {
    let (pair, cx) = showing(cx, "", "");
    wrap(&pair, LongLines::Wrap, cx);
    let short = lines(30, |_| false);
    show(&pair, plain(&short), plain(&short), cx);
    settle(cx);
    let before = levels(&pair, (0..30).map(|n| (n, n)), cx).1;

    show(&pair, plain(&short), plain(&lines(30, |n| n == 1)), cx);

    let after = levels(&pair, (0..30).map(|n| (n, n)), cx).1;
    assert!(after[0] > before[0], "the old side has more rows too: {after:?}");
    assert_level(&pair, (0..30).map(|n| (n, n)), cx, "a line longer on the new side");
}

/// A side wraps its lines for the first time as it's first laid out, after the side before it was made level with
/// it, so the two are level a frame later.
#[gpui_kit::test]
fn a_side_just_made_is_level_with_the_other_a_frame_after_its_first(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(cx);
    });
    let (view, cx) = cx.add_window_view(CodeView::new);
    wrap(&view, LongLines::Wrap, cx);
    view.update_in(cx, |view, window, cx| view.show(plain(&lines(30, |n| n % 2 == 0)), window, cx));
    settle(cx);

    show(&view, plain(&lines(30, |n| n % 2 == 0)), plain(&lines(30, |n| n % 3 == 0)), cx);
    settle(cx);

    assert_level(&view, (0..30).map(|n| (n, n)), cx, "one side become two");
}
