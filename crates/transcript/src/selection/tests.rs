use std::cell::Cell;
use std::time::Instant;

use gpui_kit::{Bounds, Pixels, TestAppContext, point, px, size};
use look::motion::ScrollingOn;
use protocol::model::Seq;

use super::test_layouts::in_pieces;
use super::{Asked, Drag, End, Geometry, Scroller, Selection, Unit, Way};
use crate::reveal::Wanted;
use crate::texts::{Of, TextAt, TextKey, Texts};

#[gpui_kit::test]
fn a_selection_stays_in_a_text_that_moves(cx: &mut TestAppContext) {
    let texts = Texts::without_redraws();
    let focus = cx.update(|cx| cx.focus_handle());
    let selection = Selection::new(texts.clone(), focus);
    let (reply, written, recorded) =
        (TextKey::named("reply"), TextAt::only(Seq::new(1), 0), TextAt::only(Seq::new(7), 0));
    texts.drawn_as(&reply, written, "Hello world");
    let end = |byte| End { text: reply.clone(), leaf: 0, byte };
    selection.inner.borrow_mut().set(Some((end(0), end(5))));
    texts.new_frame();

    texts.drawn_as(&reply, recorded, "Hello world");

    assert_eq!(selection.text(), "Hello");
    assert_eq!(selection.held(), Some(recorded..=recorded), "and it's where it is now that's kept for a copy");
}

/// The text a press was on is kept with nothing selected, so a shift-click can extend from it once its row's been let
/// go of.
#[gpui_kit::test]
fn the_text_a_press_was_on_is_kept_with_nothing_selected(cx: &mut TestAppContext) {
    let texts = Texts::without_redraws();
    let focus = cx.update(|cx| cx.focus_handle());
    let selection = Selection::new(texts.clone(), focus);
    let (reply, at) = (TextKey::named("reply"), TextAt::only(Seq::new(3), 0));
    texts.drawn_as(&reply, at, "Hello world");
    let pressed = End { text: reply, leaf: 0, byte: 2 };

    selection.inner.borrow_mut().set(Some((pressed.clone(), pressed)));

    assert_eq!(selection.text(), "", "nothing's selected");
    assert_eq!(selection.held(), Some(at..=at), "but the text's kept");
}

/// A text that shows only the space between its lines shows none of its leaves, though the space is within its bounds,
/// so nothing finds a place in a line of it that doesn't show. Once a line shows, its leaf does.
#[gpui_kit::test]
fn a_text_that_shows_only_the_space_between_its_lines_shows_none_of_its_leaves(cx: &mut TestAppContext) {
    let selection = Selection::new(Texts::without_redraws(), cx.update(|cx| cx.focus_handle()));
    let (pieces, layouts) = in_pieces(cx.add_empty_window(), &["abc", "de"], 6.0);
    let (above, top) = (layouts[0].bounds().bottom(), layouts[1].bounds().top());
    let space = Bounds::from_corners(point(px(0.0), above + px(1.0)), point(px(200.0), top - px(1.0)));
    let into_the_second = Bounds::from_corners(space.origin, point(px(200.0), top + px(1.0)));
    let (output, at) = (TextKey::named("output"), TextAt::only(Seq::new(1), 0));
    // How many of its leaves show, drawn in a new frame where what shows of it is `shows`.
    let draw = |shows| {
        selection.new_frame();
        selection.drawn(output.clone(), at, shows, None, [(0, Geometry::Plain(pieces.clone()))]);
        selection.inner.borrow().drawn[0].showing().count()
    };

    assert!(pieces.bounds().intersects(&space), "the space is within the text's bounds");
    assert_eq!(draw(space), 0, "but none of its leaves shows there");
    assert_eq!(draw(into_the_second), 1, "and its leaf shows once the second line does");
}

#[derive(Default)]
struct Scrolling(Cell<Pixels>);

const END: Pixels = px(1000.0);

impl Scroller for Scrolling {
    fn scroll_down(&self, by: Pixels) {
        self.0.set((self.0.get() + by).clamp(px(0.0), END));
    }

    fn scrolled(&self) -> Pixels {
        self.0.get()
    }

    fn show(&self, _: Of) -> bool {
        true
    }

    fn to_start(&self) {
        self.0.set(px(0.0));
    }

    fn to_end(&self, _: Instant) {
        self.0.set(END);
    }
}

/// Such as a match whose row loaded as it went, which would scroll back to it once the drag was done.
#[gpui_kit::test]
fn a_drag_held_past_the_edge_takes_over_from_what_was_being_brought_into_view(cx: &mut TestAppContext) {
    let selection = Selection::new(Texts::without_redraws(), cx.update(|cx| cx.focus_handle()));
    let window = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)));
    let pressed = End { text: TextKey::named("reply"), leaf: 0, byte: 0 };
    selection.inner.borrow_mut().drag = Some(Drag {
        pointer: point(px(10.0), window.bottom() + px(40.0)),
        unit: Unit::Character,
        chosen: (pressed.clone(), pressed),
        scrolling: ScrollingOn::default(),
        area: None,
        area_scrolling: ScrollingOn::default(),
    });
    selection.reveal().want(Wanted::Match, Of::Event(Seq::new(1)));

    selection.frame_started(window, &Scrolling::default(), Instant::now());

    assert!(!selection.reveal().wants(Wanted::Match), "it isn't brought into view once the drag's done");
}

/// A line by what a line is, a screen by most of what's in view, adding up the presses between two frames, and to the
/// start and the end, which takes the place of a line asked before it.
#[gpui_kit::test]
fn the_keys_that_scroll_a_page_scroll_once_as_the_next_frame_starts(cx: &mut TestAppContext) {
    let selection = Selection::new(Texts::without_redraws(), cx.update(|cx| cx.focus_handle()));
    let window = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)));
    let scrolling = Scrolling::default();
    let frame = |asked: &[Asked]| {
        for asked in asked {
            selection.paging().ask(*asked);
        }
        let started = selection.frame_started(window, &scrolling, Instant::now());
        selection.texts_laid_out(window, &scrolling, started);
        scrolling.scrolled()
    };

    let two_screens = frame(&[Asked::Screens(1.0), Asked::Screens(1.0)]);
    let a_line_up = frame(&[Asked::By(px(-20.0))]);
    let after = frame(&[]);
    let end = frame(&[Asked::To(Way::On)]);
    let start = frame(&[Asked::By(px(20.0)), Asked::To(Way::Back)]);

    assert_eq!(two_screens, px(350.0), "two screens, each an eighth short of the window");
    assert_eq!(a_line_up, px(330.0));
    assert_eq!(after, px(330.0), "and once");
    assert_eq!(end, END);
    assert_eq!(start, px(0.0));
}

#[gpui_kit::test]
fn the_keys_that_scroll_a_page_take_over_from_what_was_being_brought_into_view(cx: &mut TestAppContext) {
    let selection = Selection::new(Texts::without_redraws(), cx.update(|cx| cx.focus_handle()));
    let window = Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)));
    selection.reveal().want(Wanted::Match, Of::Event(Seq::new(1)));
    selection.paging().ask(Asked::Screens(-1.0));

    selection.frame_started(window, &Scrolling::default(), Instant::now());

    assert!(!selection.reveal().wants(Wanted::Match), "it isn't brought into view after");
}
