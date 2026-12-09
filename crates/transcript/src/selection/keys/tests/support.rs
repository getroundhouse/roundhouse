use std::cell::{Cell, RefCell};
use std::time::Instant;

use gpui_kit::{Bounds, Pixels, TestAppContext, VisualTestContext, point, px, size};

use super::super::super::{End, Scroller, Selection};
use super::super::Step;
use crate::texts::{Of, TextKey, Texts};

pub(super) fn selecting<'a>(cx: &'a mut TestAppContext, texts: &Texts) -> (Selection, &'a mut VisualTestContext) {
    let selection = Selection::new(texts.clone(), cx.update(|cx| cx.focus_handle()));
    (selection, cx.add_empty_window())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Asked {
    Down(Pixels),
    Show(Of),
}

/// Notes what it's asked to do, and does it, until it's `at_the_end`, where a scroll moves nothing.
#[derive(Default)]
pub(super) struct Scrolling {
    pub(super) asked: RefCell<Vec<Asked>>,
    pub(super) scrolled: Cell<Pixels>,
    pub(super) at_the_end: Cell<bool>,
    pub(super) shows: bool,
}

impl Scroller for Scrolling {
    fn scroll_down(&self, by: Pixels) {
        self.asked.borrow_mut().push(Asked::Down(by));
        if !self.at_the_end.get() {
            self.scrolled.set(self.scrolled.get() + by);
        }
    }

    fn scrolled(&self) -> Pixels {
        self.scrolled.get()
    }

    fn show(&self, of: Of) -> bool {
        self.asked.borrow_mut().push(Asked::Show(of));
        if self.shows {
            return false;
        }
        self.scrolled.set(self.scrolled.get() + px(1.0));
        true
    }

    /// The keys that move an end never go to the start, nor the end.
    fn to_start(&self) {
        unreachable!("only the keys that scroll a page go to the start");
    }

    fn to_end(&self, _: Instant) {
        unreachable!("only the keys that scroll a page go to the end");
    }
}

pub(super) fn frame(selection: &Selection, scrolling: &Scrolling, bounds: Bounds<Pixels>, draw: impl FnOnce()) -> bool {
    let started = selection.frame_started(bounds, scrolling, Instant::now());
    draw();
    selection.texts_laid_out(bounds, scrolling, started)
}

pub(super) fn a_window() -> Bounds<Pixels> {
    Bounds::new(point(px(0.0), px(0.0)), size(px(200.0), px(200.0)))
}

pub(super) fn step(selection: &Selection, window: &mut VisualTestContext, step: Step) {
    window.update(|window, cx| selection.step(step, window, cx));
}

pub(super) fn place(text: &TextKey, leaf: u64, byte: usize) -> End {
    End { text: text.clone(), leaf, byte }
}
