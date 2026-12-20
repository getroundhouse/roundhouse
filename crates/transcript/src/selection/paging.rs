//! The keys that scroll a view as a page are bound to the actions a text box moves its cursor with, since a view of the
//! texts has no cursor. A key asks, and what scrolls the texts does it as the next frame starts, when how much of the
//! view is in sight is known.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::input::{MoveDown, MovePageDown, MovePageUp, MoveToEnd, MoveToStart, MoveUp};
use gpui_kit::{Action, App, Bounds, Div, InteractiveElement as _, Pixels, Window};

use super::{Scroller, Way};

/// Leaving an eighth of what's in sight, so what was at its edge still shows, as a browser's Page Down does.
const SCREEN: f32 = 0.875;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Asked {
    /// Down, or up for less than nothing, which is a line at a time.
    By(Pixels),
    /// Down, or up for fewer than none.
    Screens(f32),
    To(Way),
}

/// Keys pressed between two frames add to it if they're the same kind of move, as a key held down repeating can be.
/// Cheap to clone.
#[derive(Clone, Default)]
pub(crate) struct Paging(Rc<Cell<Option<Asked>>>);

impl Paging {
    /// Replaces what was asked before if it's another kind of move, since going to an end leaves nothing of a line
    /// before.
    pub(crate) fn ask(&self, asked: Asked) {
        let both = match (self.0.get(), asked) {
            (Some(Asked::By(before)), Asked::By(by)) => Asked::By(before + by),
            (Some(Asked::Screens(before)), Asked::Screens(screens)) => Asked::Screens(before + screens),
            (_, asked) => asked,
        };
        self.0.set(Some(both));
    }

    /// Says whether the keys had asked anything.
    pub(super) fn scroll(&self, scroller: &dyn Scroller, in_view: Bounds<Pixels>, now: Instant) -> bool {
        let Some(asked) = self.0.take() else { return false };
        match asked {
            Asked::By(by) => scroller.scroll_down(by),
            Asked::Screens(screens) => scroller.scroll_down(in_view.size.height * SCREEN * screens),
            Asked::To(Way::Back) => scroller.to_start(),
            Asked::To(Way::On) => scroller.to_end(now),
        }
        true
    }

    /// A line is the window's line height, as the wheel turns one.
    pub(super) fn with_keys(&self, view: Div) -> Div {
        (view.on_action(self.asking::<MoveUp>(|window| Asked::By(-window.line_height()))))
            .on_action(self.asking::<MoveDown>(|window| Asked::By(window.line_height())))
            .on_action(self.asking::<MovePageUp>(|_| Asked::Screens(-1.0)))
            .on_action(self.asking::<MovePageDown>(|_| Asked::Screens(1.0)))
            .on_action(self.asking::<MoveToStart>(|_| Asked::To(Way::Back)))
            .on_action(self.asking::<MoveToEnd>(|_| Asked::To(Way::On)))
    }

    fn asking<A: Action>(&self, asked: fn(&Window) -> Asked) -> impl Fn(&A, &mut Window, &mut App) + 'static {
        let paging = self.clone();
        move |_, window, _| {
            paging.ask(asked(window));
            window.refresh();
        }
    }
}
