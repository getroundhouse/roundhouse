//! The diff's lines, in one column or side by side, in the viewer the file tab's lines are in, with what the diff
//! draws between them and the button that adds a comment to a line.

use std::cell::RefCell;
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::rc::Rc;

use code_view::{CodeView, DrawRows, LineControl, Lines};
use gpui_kit::{App, ClipboardItem, Context, Entity, Focusable as _, SharedString, Window};
use protocol::model::DiffSide;

use super::FileDiff;
use super::draw::{add_button, between};
use super::feed::{CommentLine, Fed, key_of};
use super::layout::Band;

/// What the diff draws between lines, by key, and where a comment on each side's lines goes, as last put in the
/// viewer, which they change with.
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) bands: HashMap<u64, Band>,
    pub(super) at: Vec<Vec<CommentLine>>,
}

pub(super) type Shared = Rc<RefCell<Drawn>>;

/// The viewer for the diff's lines, drawing its bands and the button that adds a comment to a line.
fn new_viewer(drawn: &Shared, window: &mut Window, cx: &mut Context<FileDiff>) -> Entity<CodeView> {
    let view = cx.weak_entity();
    let rows: DrawRows = {
        let (view, drawn) = (view.clone(), drawn.clone());
        Rc::new(move |key, gutter, window, cx| {
            let band = drawn.borrow().bands.get(&key).cloned();
            between(band.as_ref(), gutter, view.clone(), window, cx)
        })
    };
    let control: LineControl = {
        let view = view.clone();
        Rc::new(move |side, line, shown, window, cx| add_button((side, line), shown, view.clone(), window, cx))
    };
    let lines = crate::long_lines::viewer(window, cx);
    lines.update(cx, |lines, cx| {
        lines.cover_signs(
            move |column, row, cx| view.upgrade().is_some_and(|diff| diff.read(cx).marked(column, row)),
            cx,
        );
        lines.draw_rows_with(rows, cx);
        lines.control_lines_with(control, cx);
    });
    lines
}

impl FileDiff {
    /// A removed line has no position in the current file. Prefer the next survivor at a tie.
    pub(crate) fn current_line(&self, cx: &App) -> Option<NonZeroU32> {
        if !self.shows_lines(cx) {
            return None;
        }
        let row = self.viewer.as_ref()?.read(cx).place(cx);
        let drawn = self.between.borrow();
        new_lines(drawn.at.last()?)
            .min_by_key(|(i, _)| (i.abs_diff(row), *i < row))
            .and_then(|(_, n)| NonZeroU32::new(n))
    }

    pub(crate) fn near(&mut self, line: NonZeroU32, cx: &mut Context<Self>) {
        self.near = Some(line);
        self.lay_out_again(cx);
    }

    /// Measures `band` again, as what's in it changed, such as a comment's box as it's typed in.
    pub(super) fn measure_again(&self, band: &Band, cx: &mut App) {
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, cx| viewer.measure_again(key_of(band), cx));
        }
    }

    /// Measures every comment again, as one may have changed.
    pub(super) fn measure_comments_again(&self, cx: &mut App) {
        let comments: Vec<Band> =
            self.between.borrow().bands.values().filter(|band| matches!(band, Band::Comment(_))).cloned().collect();
        for band in &comments {
            self.measure_again(band, cx);
        }
    }

    /// Copies what's selected of the lines, as the menu's Copy does while the keyboard is elsewhere.
    pub(crate) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(selected) = self.selected_text(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
        }
    }

    /// Opens the find bar over the lines, or brings the keyboard back to it. The lines folded away aren't looked
    /// through, as they aren't in the viewer.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, cx| viewer.find(window, cx));
        }
    }

    pub fn find_next(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, cx| viewer.find_next(forward, window, cx));
        }
    }

    /// How far the lines are scrolled sideways, both sides at once side by side.
    #[cfg(any(test, feature = "testing"))]
    pub fn scrolled_across(&self, cx: &App) -> gpui_kit::Pixels {
        self.viewer.as_ref().map_or(gpui_kit::px(0.0), |lines| -lines.read(cx).scrolled(cx).x)
    }

    /// The line at the top of the view, of the side with the keyboard, or that had it last, side by side.
    #[cfg(any(test, feature = "testing"))]
    pub fn line_at_the_top(&self, cx: &App) -> Option<String> {
        let lines = self.viewer.as_ref()?.read(cx);
        let top = lines.in_view(cx)?.start;
        lines.text().lines().nth(top).map(ToString::to_string)
    }

    /// Opens the folded lines `lines`, by their numbers on the old side, as a fold's arrow does.
    #[cfg(any(test, feature = "testing"))]
    pub fn open_folded(&mut self, lines: std::ops::Range<u32>, cx: &mut Context<Self>) {
        self.open(lines, cx);
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn find_says(&self, cx: &App) -> Option<String> {
        self.viewer.as_ref()?.read(cx).find_says(cx)
    }

    /// What's selected of the lines, on whichever side it's on, if anything is.
    pub fn selected_text(&self, cx: &App) -> Option<SharedString> {
        self.viewer.as_ref().map(|viewer| viewer.read(cx).selected(cx)).filter(|selected| !selected.is_empty())
    }

    /// The fed lines show, one column or side by side, with what's drawn between them, in the same step. A file
    /// shown afresh starts over at its top.
    pub(super) fn put_lines(&mut self, fed: Fed, settled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Fed { columns, bands } = fed;
        let (lines, at): (Vec<Lines>, Vec<Vec<CommentLine>>) = columns.into_iter().unzip();
        let target = self.near.and_then(|line| {
            let wanted = line.get();
            let (row, n) = new_lines(at.last()?).min_by_key(|(_, n)| n.abs_diff(wanted))?;
            if n == wanted || settled {
                self.near = None;
            }
            NonZeroU32::new(u32::try_from(row + 1).ok()?)
        });
        if self.drag.is_some() && self.between.borrow().at != at {
            self.drag = None;
        }
        *self.between.borrow_mut() = Drawn { bands, at };
        let fresh = std::mem::take(&mut self.fresh);
        let viewer = if let Some(viewer) = &self.viewer {
            viewer.clone()
        } else {
            let viewer = new_viewer(&self.between, window, cx);
            self.viewer = Some(viewer.clone());
            viewer
        };
        viewer.update(cx, |viewer, cx| {
            if fresh {
                viewer.clear(window, cx);
            }
            let mut lines = lines.into_iter();
            match (lines.next(), lines.next()) {
                (Some(old), Some(new)) => viewer.show_side_by_side(old, new, window, cx),
                (Some(one), None) => viewer.show(one, window, cx),
                (None, _) => {}
            }
            if let Some(row) = target {
                viewer.show_lines(row..=row, cx);
            }
        });
        // The keyboard goes from the tab to the lines as they show.
        if self.focus.is_focused(window) && self.shows_lines(cx) {
            window.focus(&self.focus_handle(cx), cx);
        }
        if fresh {
            cx.notify();
        }
    }
}

fn new_lines(at: &[CommentLine]) -> impl Iterator<Item = (usize, u32)> + '_ {
    at.iter().enumerate().filter_map(|(row, line)| match line.at() {
        Some((DiffSide::New, n)) => Some((row, n)),
        _ => None,
    })
}
