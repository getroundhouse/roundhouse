use std::time::Duration;

use gpui_kit::base::input::EditorState;
use gpui_kit::{
    AppContext as _, Entity, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, VisualTestContext,
    point, px,
};

use super::side_by_side::{draw, editors_of, focus, over, showing};
use crate::CodeView;
use crate::testing::numbered;

/// A line in view at the top of the text and a few rows down it.
const LINE: usize = 5;

/// Two sides of text longer than the window, each bouncing at its ends.
fn bouncing(cx: &mut TestAppContext) -> (Entity<CodeView>, [Entity<EditorState>; 2], &mut VisualTestContext) {
    let (pair, cx) = showing(cx, &numbered(80), &numbered(80));
    let editors = cx.read_entity(&pair, |pair, _| editors_of(pair));
    // An editor bounces by itself only where the platform's views do.
    for editor in &editors {
        cx.update(|_, cx| editor.update(cx, |editor, cx| editor.set_scroll_bounce(true, cx)));
    }
    draw(cx);
    (pair, editors, cx)
}

/// Where each side draws the top of [`LINE`].
fn tops(editors: &[Entity<EditorState>; 2], cx: &VisualTestContext) -> [Pixels; 2] {
    editors.clone().map(|editor| cx.read_entity(&editor, |editor, _| editor.row_bounds(LINE).unwrap().top()))
}

/// One packet from a trackpad, and the frame after it.
fn swipe(at: Point<Pixels>, by: f32, touch_phase: TouchPhase, cx: &mut VisualTestContext) {
    let delta = ScrollDelta::Pixels(point(px(0.0), px(by)));
    cx.simulate_event(ScrollEvent { position: at, delta, touch_phase, ..Default::default() });
    cx.run_until_parked();
    draw(cx);
}

/// Draws the frames of the way back, in each of which the sides are level, until both are at `rest`.
fn come_back_as_one(editors: &[Entity<EditorState>; 2], rest: [Pixels; 2], when: &str, cx: &mut VisualTestContext) {
    let mut on_the_way = 0;
    for frame in 0..120 {
        cx.executor().advance_clock(Duration::from_millis(16));
        draw(cx);
        let [old, new] = tops(editors, cx);
        assert_eq!(old, new, "{when}, frame {frame} of the way back");
        on_the_way += usize::from(old != rest[0]);
    }
    assert!(on_the_way > 2, "{when}: it came back over several frames: {on_the_way}");
    assert_eq!(tops(editors, cx), rest, "{when}: back");
}

/// A swipe that goes on past the top of one side pulls both sides down as one, and they come back as one, whichever
/// side the pointer is over and whichever has the keyboard.
#[gpui_kit::test]
fn a_side_pulled_past_its_end_takes_the_other_with_it(cx: &mut TestAppContext) {
    let (pair, editors, cx) = bouncing(cx);
    let rest = tops(&editors, cx);
    assert_eq!(rest[0], rest[1]);

    for pulled in [0, 1] {
        focus(&pair, 1 - pulled, cx);
        let at = over(&pair, pulled, cx);
        swipe(at, 20.0, TouchPhase::Started, cx);
        swipe(at, 300.0, TouchPhase::Moved, cx);

        let stretch = cx.read_entity(&editors[pulled], |editor, _| editor.scroll_stretch()).unwrap();
        assert!(stretch > px(0.0), "side {pulled} is pulled past its top: {stretch:?}");
        assert_eq!(tops(&editors, cx), [rest[0] + stretch; 2], "and both sides are drawn that far down");

        swipe(at, 0.0, TouchPhase::Ended, cx);
        come_back_as_one(&editors, rest, &format!("side {pulled} let go"), cx);
    }
}

/// Text flung into its top throws the edge past it, with the finger already lifted, and both sides go with it.
#[gpui_kit::test]
fn text_flung_into_its_end_on_one_side_throws_both_sides_past_it(cx: &mut TestAppContext) {
    let (pair, editors, cx) = bouncing(cx);
    let rest = tops(&editors, cx);

    for flung in [0, 1] {
        focus(&pair, 1 - flung, cx);
        let at = over(&pair, flung, cx);
        swipe(at, -20.0, TouchPhase::Started, cx);
        swipe(at, -20.0, TouchPhase::Moved, cx);
        swipe(at, 0.0, TouchPhase::Ended, cx);
        assert_eq!(tops(&editors, cx), [rest[0] - px(40.0); 2], "scrolled down a little");

        // What a trackpad sends after the finger lifts: the first is all scroll, and the second runs into the top.
        swipe(at, 30.0, TouchPhase::Moved, cx);
        swipe(at, 200.0, TouchPhase::Moved, cx);
        let thrown = cx.read_entity(&editors[flung], |editor, _| editor.scroll_stretch());
        assert!(thrown.is_some(), "side {flung}'s edge is on its way");
        let [old, new] = tops(&editors, cx);
        assert_eq!(old, new, "side {flung}, as it's thrown");

        come_back_as_one(&editors, rest, &format!("side {flung} flung"), cx);
    }
}
