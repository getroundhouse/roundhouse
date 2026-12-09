//! An area in a row that scrolls, such as a call's output, scrolls itself to what's wanted as the frame paints, and
//! what scrolls the texts scrolls to it as the next frame starts. So the area goes first, and the two settle in a frame
//! or two.
//!
//! A match is brought in with room above it, since it's gone to from wherever the chat was. The end of what's selected
//! is brought in by as little as it takes, so a key held down scrolls a line at a time.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::{Bounds, ElementId, IntoElement, Pixels, Styled as _, TextLayout, canvas, px};

use crate::texts::Of;

/// The room kept between what's brought into view and the edge, so it isn't on the very edge.
const ROOM: Pixels = px(48.0);

/// How many frames bringing something into view tries for, at most. Bringing something into view takes a few once it's
/// drawn, and more only while what it's drawn in won't settle, such as a reply that's coming in.
const FRAMES: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanted {
    Match,
    End,
}

/// Cheap to clone.
#[derive(Clone, Default)]
pub(crate) struct Reveal(Rc<RefCell<Slot>>);

#[derive(Default)]
struct Slot {
    wanted: Option<Wanted>,
    /// Where it is, for what scrolls the texts to go to, while it hasn't been drawn since it was wanted.
    at: Option<Of>,
    /// Where it was last drawn, unless what it's drawn in scrolled after.
    drawn: Option<Drawn>,
    /// Whether an area that scrolls what it's in has scrolled since it was last drawn, so it's still to be drawn
    /// there.
    moved: bool,
    frames: u32,
    #[cfg(any(test, feature = "testing"))]
    visible: Option<Bounds<Pixels>>,
    #[cfg(any(test, feature = "testing"))]
    painted: Option<Bounds<Pixels>>,
}

#[derive(Clone, Debug)]
pub(crate) struct Drawn {
    pub(crate) area: Option<ElementId>,
    pub(crate) bounds: Bounds<Pixels>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Scroll {
    /// Shows what's wanted, since it hasn't been drawn since it was wanted.
    Show(Of),
    /// Up for less than nothing.
    By(Pixels),
}

impl std::fmt::Debug for Reveal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let slot = self.0.borrow();
        f.debug_struct("Reveal").field("wanted", &slot.wanted).field("drawn", &slot.drawn).finish_non_exhaustive()
    }
}

impl Reveal {
    /// Asks for `what` at `at` to be brought into view, in place of anything asked for before, forgetting where that
    /// was drawn.
    pub(crate) fn want(&self, what: Wanted, at: Of) {
        let mut slot = self.0.borrow_mut();
        slot.wanted = Some(what);
        (slot.at, slot.drawn, slot.moved) = (Some(at), None, false);
        slot.frames = FRAMES;
        #[cfg(any(test, feature = "testing"))]
        if what == Wanted::Match {
            slot.painted = None;
        }
    }

    pub(crate) fn wants(&self, what: Wanted) -> bool {
        self.0.borrow().wanted == Some(what)
    }

    pub(crate) fn wants_anything(&self) -> bool {
        self.0.borrow().wanted.is_some()
    }

    /// Forgets what it was to bring into view, once that's in view or the person has taken the view elsewhere, such as
    /// with the keys that scroll a page, which it would otherwise scroll back from.
    pub(crate) fn done(&self) {
        let mut slot = self.0.borrow_mut();
        slot.wanted = None;
        slot.drawn = None;
    }

    pub(crate) fn done_with(&self, what: Wanted) {
        if self.wants(what) {
            self.done();
        }
    }

    pub(crate) fn drawn_at(&self, what: Wanted, bounds: Bounds<Pixels>, area: Option<ElementId>) {
        let mut slot = self.0.borrow_mut();
        #[cfg(any(test, feature = "testing"))]
        if what == Wanted::Match {
            slot.painted = Some(bounds);
        }
        if slot.wanted == Some(what) {
            (slot.at, slot.drawn, slot.moved) = (None, Some(Drawn { area, bounds }), false);
        }
    }

    /// It's done once what's wanted is in view, or once it isn't drawn though its text has been gone to, and gives up
    /// once it has no frames left.
    pub(crate) fn as_frame_starts(&self, visible: Bounds<Pixels>) -> Option<Scroll> {
        let mut slot = self.0.borrow_mut();
        #[cfg(any(test, feature = "testing"))]
        {
            slot.visible = Some(visible);
        }
        let wanted = slot.wanted?;
        let Some(frames) = slot.frames.checked_sub(1) else {
            slot.wanted = None;
            return None;
        };
        slot.frames = frames;
        let Some(drawn) = slot.drawn.take() else {
            if std::mem::take(&mut slot.moved) {
                return None;
            }
            let at = slot.at.take();
            slot.wanted = at.is_some().then_some(wanted);
            return at.map(Scroll::Show);
        };
        let by = scrolls(wanted, visible, drawn.bounds).0;
        slot.wanted = by.is_some().then_some(wanted);
        by.map(Scroll::By)
    }

    /// How far `area` should scroll down and across to bring what's wanted into view, if that's drawn in it. Once the
    /// area has, it says so with [`Reveal::moved`].
    pub(crate) fn in_area(
        &self,
        area: &ElementId,
        visible: Bounds<Pixels>,
    ) -> Option<(Option<Pixels>, Option<Pixels>)> {
        let slot = self.0.borrow();
        let wanted = slot.wanted?;
        let drawn = slot.drawn.as_ref().filter(|drawn| drawn.area.as_ref() == Some(area))?;
        let (down, across) = scrolls(wanted, visible, drawn.bounds);
        (down.is_some() || across.is_some()).then_some((down, across))
    }

    pub(crate) fn moved(&self) {
        let mut slot = self.0.borrow_mut();
        (slot.drawn, slot.moved) = (None, true);
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn shows_in_view(&self) -> Option<bool> {
        let slot = self.0.borrow();
        let (painted, visible) = (slot.painted?, slot.visible?);
        Some(painted.top() >= visible.top() && painted.bottom() <= visible.bottom())
    }
}

/// Draws nothing, and says where the match was drawn, once it has been.
pub(crate) fn here(layout: TextLayout, start: usize, area: Option<ElementId>, reveal: Reveal) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |_, (), _, _| {
            let Some(at) = layout.position_for_index(start) else { return };
            let bounds = Bounds::new(at, gpui_kit::size(px(1.0), layout.line_height()));
            reveal.drawn_at(Wanted::Match, bounds, area.clone());
        },
    )
    .absolute()
    .size_0()
}

/// Up and left are less than nothing.
fn scrolls(wanted: Wanted, visible: Bounds<Pixels>, bounds: Bounds<Pixels>) -> (Option<Pixels>, Option<Pixels>) {
    let by: fn(Range<Pixels>, Range<Pixels>) -> Option<Pixels> = match wanted {
        Wanted::Match => with_room,
        Wanted::End => least_scroll,
    };
    let down = by(visible.top()..visible.bottom(), bounds.top()..bounds.bottom());
    (down, by(visible.left()..visible.right(), bounds.left()..bounds.right()))
}

/// How far to scroll to show `bounds` with room before it, of at most a quarter of the view, or `None` while it's in
/// view already. Back is less than nothing.
fn with_room(visible: Range<Pixels>, bounds: Range<Pixels>) -> Option<Pixels> {
    let inside = bounds.start >= visible.start && bounds.end <= visible.end;
    (!inside).then(|| bounds.start - visible.start - ROOM.min((visible.end - visible.start) / 4.0))
}

/// What's as long as the view, or longer, is brought in from its start.
fn least_scroll(visible: Range<Pixels>, bounds: Range<Pixels>) -> Option<Pixels> {
    let by = if bounds.start < visible.start || bounds.end - bounds.start >= visible.end - visible.start {
        bounds.start - visible.start
    } else {
        (bounds.end - visible.end).max(Pixels::ZERO)
    };
    (by != Pixels::ZERO).then_some(by)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Bounds, ElementId, Pixels, point, px, size};
    use protocol::model::Seq;

    use super::{Reveal, Scroll, Wanted, scrolls};
    use crate::texts::Of;

    fn view(tall: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(0.0), px(0.0)), size(px(300.0), px(tall)))
    }

    fn at(x: f32, y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(1.0), px(20.0)))
    }

    #[test]
    fn a_match_comes_into_view_with_room_before_it_and_the_end_by_as_little_as_it_takes() {
        let match_ = |visible, drawn| scrolls(Wanted::Match, visible, drawn);
        let end = |visible, drawn| scrolls(Wanted::End, visible, drawn);

        assert_eq!(match_(view(400.0), at(10.0, 500.0)), (Some(px(452.0)), None), "below, with 48 above it");
        assert_eq!(end(view(400.0), at(10.0, 500.0)), (Some(px(120.0)), None), "below, to the view's bottom");
        assert_eq!(match_(view(400.0), at(10.0, -100.0)), (Some(px(-148.0)), None), "above");
        assert_eq!(end(view(400.0), at(10.0, -100.0)), (Some(px(-100.0)), None), "above, to the view's top");
        assert_eq!(match_(view(400.0), at(400.0, 100.0)), (None, Some(px(352.0))), "off to the right, across");
        assert_eq!(end(view(400.0), at(400.0, 100.0)), (None, Some(px(101.0))), "off to the right, to the view's edge");
        assert_eq!(
            match_(view(100.0), at(10.0, 200.0)),
            (Some(px(175.0)), None),
            "with room a quarter of a short view"
        );
        assert_eq!(end(view(10.0), at(10.0, 50.0)), (Some(px(50.0)), None), "taller than the view, from its top");
        assert_eq!(match_(view(400.0), at(10.0, 100.0)), (None, None), "in view");
        assert_eq!(end(view(400.0), at(10.0, 100.0)), (None, None), "in view");
    }

    #[test]
    fn it_goes_to_its_text_until_it_s_drawn_and_waits_for_it_only_where_an_area_scrolled_it() {
        let (reveal, of, area) = (Reveal::default(), Of::Event(Seq::new(1)), ElementId::Name("output".into()));

        reveal.want(Wanted::Match, of);
        assert_eq!(reveal.as_frame_starts(view(400.0)), Some(Scroll::Show(of)), "to its row first");
        assert_eq!(reveal.as_frame_starts(view(400.0)), None, "and not drawn after that, as a closed thought isn't");
        assert!(!reveal.wants(Wanted::Match), "it's done with it");

        reveal.want(Wanted::End, of);
        reveal.drawn_at(Wanted::End, at(10.0, 500.0), Some(area));
        reveal.moved();
        assert_eq!(reveal.as_frame_starts(view(400.0)), None, "where an area scrolled it, it waits to be drawn there");
        assert!(reveal.wants(Wanted::End), "rather than being done");
        reveal.drawn_at(Wanted::Match, at(10.0, 500.0), None);
        assert_eq!(reveal.as_frame_starts(view(400.0)), None, "a match drawn isn't the end");
        assert!(!reveal.wants(Wanted::End), "which, drawn nowhere, it's done with");

        reveal.want(Wanted::End, of);
        reveal.drawn_at(Wanted::End, at(10.0, 500.0), None);
        assert_eq!(reveal.as_frame_starts(view(400.0)), Some(Scroll::By(px(120.0))), "drawn, it's scrolled to");
        reveal.drawn_at(Wanted::End, at(10.0, 380.0), None);
        assert_eq!(reveal.as_frame_starts(view(400.0)), None, "until it's in view");
        assert!(!reveal.wants(Wanted::End), "when it's done");
    }
}
