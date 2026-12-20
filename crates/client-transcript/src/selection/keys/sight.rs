//! Where nothing shows that a move can go to, such as past the window's bottom, the move waits while what scrolls the
//! texts scrolls a line that way each frame, as under a drag held past the edge, until something does or a scroll moves
//! nothing.
//!
//! A key, unlike a drag, can meet an end out of view, since the chat can be scrolled away from what's selected. Then
//! the `Reveal` brings the end into view first, as a text box goes back to its caret, and the move goes on once it's
//! drawn.

#[cfg(any(test, feature = "testing"))]
use gpui_kit::Bounds;
use gpui_kit::Pixels;

use super::{Step, Tried, Way};
use crate::reveal::Wanted;
use crate::selection::{End, Scroller, Selection};

#[derive(Debug)]
pub(super) struct ToDo {
    /// Let go of once anything else moves it.
    end: End,
    step: Step,
    past: bool,
    /// A line of the end's text, as last drawn.
    line: Option<Pixels>,
    /// Down, or up for less than nothing.
    scroll: Option<Pixels>,
    /// Whether the `Reveal` has been asked to bring the end into view, since it isn't drawn, or to go to where the
    /// move goes.
    drawing: bool,
}

impl ToDo {
    pub(super) fn moving(end: End, step: Step) -> Self {
        Self { end, step, past: false, line: None, scroll: None, drawing: false }
    }

    /// Whether it's moving `end` by `step`, which a key held down, repeating, goes on with.
    pub(super) fn waits_to(&self, end: &End, step: Step) -> bool {
        self.end == *end && self.step == step
    }
}

impl Selection {
    pub(super) fn go_on_by_keys(&self) {
        self.let_go_of_an_end_left_behind();
        let Some(mut to_do) = self.inner.borrow_mut().keyed.to_do.take() else { return };
        to_do.scroll = None;
        match self.try_move(&to_do.end, to_do.step, to_do.past) {
            Tried::Moved(end, run) => self.moved_to(end, run),
            Tried::Past(way) => {
                let line = self.end_drawn(&self.inner.borrow(), &to_do.end).map(|(caret, _)| caret.size.height);
                to_do.line = line.or(to_do.line);
                let Some(by) = to_do.line else { return };
                to_do.past = true;
                to_do.scroll = Some(match way {
                    Way::Back => -by,
                    Way::On => by,
                });
                self.inner.borrow_mut().keyed.to_do = Some(to_do);
            }
            // Until the `Reveal` has the end drawn, or what it goes to, or gives up, as for a text in a row that shows
            // without it.
            Tried::NotDrawn | Tried::Elsewhere(_) if to_do.drawing => {
                if self.reveal.wants(Wanted::End) {
                    self.inner.borrow_mut().keyed.to_do = Some(to_do);
                }
            }
            Tried::NotDrawn => {
                if self.bring_into_view(to_do.end.clone()) {
                    self.inner.borrow_mut().keyed.to_do = Some(ToDo { drawing: true, ..to_do });
                }
            }
            // To where what it goes to is, which draws it, as the `Reveal` goes to an end's row. The end it moves from
            // isn't what's brought into view any more, so a frame that draws it doesn't take the `Reveal` back to it.
            Tried::Elsewhere(of) => {
                self.reveal.want(Wanted::End, of);
                let mut selecting = self.inner.borrow_mut();
                selecting.keyed.revealing = None;
                selecting.keyed.to_do = Some(ToDo { drawing: true, ..to_do });
            }
            Tried::Nowhere => {}
        }
    }

    pub(in crate::selection) fn scroll_for_keys(&self, scroller: &dyn Scroller) -> bool {
        self.let_go_of_an_end_left_behind();
        let by = self.inner.borrow_mut().keyed.to_do.as_mut().and_then(|to_do| to_do.scroll.take());
        by.inspect(|by| scroller.scroll_down(*by)).is_some()
    }

    /// Forgets what the keys were to do once they went nowhere, as at the chat's start or end, so what they waited for
    /// isn't there.
    pub(in crate::selection) fn keys_went_nowhere(&self) {
        self.inner.borrow_mut().keyed.to_do = None;
    }

    pub(in crate::selection) fn keys_laid_out(&self) -> bool {
        if self.inner.borrow().keyed.to_do.is_some() {
            self.go_on_by_keys();
        }
        let selecting = self.inner.borrow();
        if let Some(end) = selecting.keyed.revealing.as_ref().filter(|_| self.reveal.wants(Wanted::End))
            && let Some((caret, drawn)) = self.end_drawn(&selecting, end)
        {
            self.reveal.drawn_at(Wanted::End, caret, drawn.area.clone());
        }
        selecting.keyed.to_do.as_ref().is_some_and(|to_do| to_do.scroll.is_some())
    }

    /// Brings `end` into view from where it was drawn in the last frame, if it was, so the next scrolls to it at once,
    /// even with a key repeating faster than that. Says whether it could, which it can't for a text never drawn.
    pub(super) fn bring_into_view(&self, end: End) -> bool {
        let Some(at) = self.texts.last_drawn_at(&end.text) else { return false };
        // In an area that scrolls, which goes first, it's for the frame to say where it's drawn, as the area paints.
        let drawn = self
            .end_drawn(&self.inner.borrow(), &end)
            .filter(|(_, drawn)| drawn.area.is_none())
            .map(|(caret, _)| caret);
        self.inner.borrow_mut().keyed.revealing = Some(end);
        self.reveal.want(Wanted::End, at.of);
        if let Some(caret) = drawn {
            self.reveal.drawn_at(Wanted::End, caret, None);
        }
        true
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn end_in(&self, bounds: Bounds<Pixels>) -> Option<bool> {
        let within = |caret: Bounds<Pixels>, bounds: Bounds<Pixels>| {
            caret.top() >= bounds.top() && caret.bottom() <= bounds.bottom()
        };
        let selecting = self.inner.borrow();
        let (caret, drawn) = self.end_drawn(&selecting, &selecting.ends.as_ref()?.1)?;
        Some(within(caret, bounds) && within(caret, drawn.bounds))
    }

    /// Lets go of what the keys were doing, as for a view that wasn't drawn in the last frame, such as another tab's,
    /// which comes back to them where it was.
    pub(in crate::selection) fn let_go_of_the_keys(&self) {
        let mut selecting = self.inner.borrow_mut();
        let to_do = selecting.keyed.to_do.take();
        if selecting.keyed.revealing.take().is_some() || to_do.is_some_and(|to_do| to_do.drawing) {
            self.reveal.done_with(Wanted::End);
        }
    }

    fn let_go_of_an_end_left_behind(&self) {
        let mut selecting = self.inner.borrow_mut();
        let far = selecting.ends.as_ref().map(|(_, far)| far.clone());
        let keyed = &mut selecting.keyed;
        if keyed.revealing.as_ref().is_some_and(|end| far.as_ref() != Some(end)) {
            keyed.revealing = None;
            self.reveal.done_with(Wanted::End);
        }
        if let Some(to_do) = keyed.to_do.take_if(|to_do| far.as_ref() != Some(&to_do.end))
            && to_do.drawing
        {
            self.reveal.done_with(Wanted::End);
        }
    }
}
