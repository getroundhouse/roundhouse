use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::Escape;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    Pixels, Point, Render, SharedString, Styled as _, Subscription, Task, Window, div,
};

use super::linked_line::LinkedLines;
use super::side::Side;
use crate::feed::{Covered, Heights, Labels};
use crate::finding::Finder;
use crate::layered::{DrawRows, Layer, Layered, LineControl};

/// What a line longer than the view is wide does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LongLines {
    /// It runs on past the edge, and the view scrolls sideways to it.
    #[default]
    RunOn,
    /// It goes on in the rows under it, so nothing is past the edge. Side by side, a line that takes fewer rows than
    /// the one beside it has blank rows under it, so the lines after them are still level.
    Wrap,
}

/// Lines of code, numbered and in colour, that can be selected, copied and searched, with what a host shows beside
/// them and between them. It shows one text, or two side by side, each selected on its own and scrolled and searched
/// as one. It's read-only unless its host saves what's typed in it, as [`CodeView::set_editable`] says.
pub struct CodeView {
    /// One, or the old lines then the new.
    pub(crate) sides: Vec<Side>,
    /// The side the keyboard was last on, which it goes back to as find closes, and which leads as the sides scroll.
    pub(crate) focused: usize,
    /// How many lines tall each row the host draws at its content's height is, the same on every side.
    pub(crate) heights: Rc<RefCell<Heights>>,
    /// How many blank rows are kept above the first line, for the find bar over it.
    pub(crate) room: usize,
    pub(crate) rows: Option<DrawRows>,
    pub(crate) control: Option<LineControl>,
    covered: Option<Covered>,
    pub(crate) layer: Rc<RefCell<Layer>>,
    /// Working out what changed in the text shown last. Showing another drops it.
    pub(super) changing: Option<Task<()>>,
    pub(crate) finding: Option<Finder>,
    pub(super) linked: Option<LinkedLines>,
    /// Whether the person can type in it.
    pub(super) editable: bool,
    pub(crate) long_lines: LongLines,
    _activation: Subscription,
}

impl CodeView {
    /// One side, showing nothing until it's given lines.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            sides: vec![Side::new(0, LongLines::default(), window, cx)],
            focused: 0,
            heights: Rc::default(),
            room: 0,
            rows: None,
            control: None,
            covered: None,
            layer: Rc::default(),
            changing: None,
            finding: None,
            linked: None,
            editable: false,
            long_lines: LongLines::default(),
            _activation: cx.observe_window_activation(window, |t, window, cx| t.window_activated(window, cx)),
        }
    }

    /// Draws the rows a feed keeps between lines with `rows`, across both sides where both keep them.
    pub fn draw_rows_with(&mut self, rows: DrawRows, cx: &mut Context<Self>) {
        self.rows = Some(rows);
        cx.notify();
    }

    /// Draws `control` in the gutter of each line in view, showing on the line the pointer is over and on marked ones.
    pub fn control_lines_with(&mut self, control: LineControl, cx: &mut Context<Self>) {
        self.control = Some(control);
        cx.notify();
    }

    /// Suppress a sign where the host draws over it, without replacing the feed on every pointer move.
    pub fn cover_signs(&mut self, covers: impl Fn(usize, usize, &App) -> bool + 'static, cx: &mut Context<Self>) {
        self.covered = Some(Rc::new(covers));
        cx.notify();
    }

    /// The whole line including wraps, in window coordinates.
    pub fn row_bounds(&self, side: usize, row: usize, cx: &App) -> Option<gpui_kit::Bounds<Pixels>> {
        self.sides.get(side)?.editor.read(cx).row_bounds(row)
    }

    /// Follow a vertical drag in its original gutter, even after scrolling the starting line out of view.
    pub fn row_at_height(&self, side: usize, y: Pixels, cx: &App) -> Option<usize> {
        let editor = self.sides.get(side)?.editor.read(cx);
        let visible = editor.visible_row_range()?;
        let first = editor.row_bounds(visible.start)?;
        if y < first.top() {
            return Some(visible.start);
        }
        let last = visible.last()?;
        if y >= editor.row_bounds(last)?.bottom() {
            return Some(last);
        }
        editor.hit_test(gpui_kit::point(first.left() + look::EDGE, y))?.row
    }

    /// A row drawn between lines can be visible even when its line has scrolled away.
    pub fn shows_annotation(&self, key: u64, cx: &App) -> bool {
        self.sides.iter().any(|side| {
            let editor = side.editor.read(cx);
            editor
                .spacers_in_view()
                .into_iter()
                .any(|(id, bounds)| id == key && editor.input_bounds().contains(&bounds.center()))
        })
    }

    /// The nearest line in the active column, including annotations anchored after a deletion.
    pub fn annotation_line(&self, key: u64) -> Option<usize> {
        self.sides[self.focused].feed.between.iter().find_map(|between| {
            if !matches!(between.rows, crate::Rows::Drawn { key: id, .. } if id == key) {
                return None;
            }
            let (crate::At::Above(row) | crate::At::Below(row)) = between.at;
            Some(row)
        })
    }

    /// Measures the row the host draws with `key` again, at its content's height, as what's in it changed.
    pub fn measure_again(&mut self, key: u64, cx: &mut Context<Self>) {
        self.layer.borrow_mut().measured.remove(&key);
        cx.notify();
    }

    /// Sets what a line longer than the view is wide does, with the line at the top of the view still there.
    pub fn set_long_lines(&mut self, long_lines: LongLines, window: &mut Window, cx: &mut Context<Self>) {
        if self.long_lines == long_lines {
            return;
        }
        self.long_lines = long_lines;
        for side in &self.sides {
            side.editor.update(cx, |editor, cx| editor.set_soft_wrap(long_lines == LongLines::Wrap, window, cx));
        }
        self.set_every_side_s_spacers(cx);
        cx.notify();
    }

    /// What the side with the keyboard, or that had it last, shows, as typed in it.
    pub fn text(&self) -> SharedString {
        self.sides[self.focused].text.clone()
    }

    /// What's selected, on whichever side it's on.
    pub fn selected(&self, cx: &App) -> SharedString {
        let selected = self.sides.iter().map(|side| side.editor.read(cx).selected_value());
        selected.max_by_key(|text| text.len()).unwrap_or_default()
    }

    /// How far its lines are scrolled down and sideways, each zero or less.
    pub fn scrolled(&self, cx: &App) -> Point<Pixels> {
        self.sides[self.focused].editor.read(cx).scroll_offset()
    }

    /// Bring a row to the top without moving the selection or marking it as a linked line.
    pub fn scroll_to_row(&self, row: usize, cx: &mut Context<Self>) {
        self.sides[self.focused].editor.update(cx, |editor, cx| editor.scroll_to_line_at(row, 0.0, cx));
    }

    /// Tell the host when scrolling or laying out the text changes which lines are visible.
    pub fn on_visible_rows(&mut self, changed: impl Fn(Range<usize>, &mut App) + 'static) {
        self.layer.borrow_mut().on_visible = Some(Rc::new(changed));
    }

    /// The lines in view, as last drawn.
    pub fn in_view(&self, cx: &App) -> Option<Range<usize>> {
        self.sides[self.focused].editor.read(cx).visible_row_range()
    }

    /// Whether the lines or the find bar have the keyboard.
    pub fn has_the_keyboard(&self, window: &Window, cx: &App) -> bool {
        let in_the_bar = self.finding.as_ref().is_some_and(|finding| finding.field.focus_handle(cx).is_focused(window));
        in_the_bar || self.sides.iter().any(|side| side.editor.focus_handle(cx).is_focused(window))
    }

    /// What's selected stays on one side, so a copy is of one side's lines.
    pub(super) fn focus_on(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.focused = side;
        for (_, other) in self.sides.iter().enumerate().filter(|(other, _)| *other != side) {
            other.editor.update(cx, |editor, cx| editor.unselect(window, cx));
        }
    }
}

impl Focusable for CodeView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.sides[self.focused].editor.focus_handle(cx)
    }
}

impl Render for CodeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The lines are in code's type, and the find bar and the rows the host draws over them in the app's.
        let drawn = self.sides.iter().enumerate().map(|(ix, side)| {
            let control =
                self.linked.as_ref().map(|link| link.bar(side, self.control.clone())).or_else(|| self.control.clone());
            let labels = Labels { feed: side.feed.clone(), side: ix, covered: self.covered.clone() };
            side.drawn(labels, &self.heights, control, window, cx)
        });
        let height = look::CodeLines::File.height(window);
        let lines =
            Layered::new(drawn.collect(), self.rows.clone(), self.layer.clone(), cx.entity_id(), height, self.focused);
        div()
            .relative()
            .size_full()
            // Escape closes the find bar while the keyboard is in it or in the lines, as it does over a chat, and is
            // left to what else is drawn over the lines, such as a comment's box.
            .on_action(cx.listener(|t, _: &Escape, window, cx| {
                if !t.has_the_keyboard(window, cx) {
                    cx.propagate();
                } else if t.finding.is_some() {
                    t.close_find(window, cx);
                } else if t.linked.is_some() {
                    t.clear_link(cx);
                } else {
                    cx.propagate();
                }
            }))
            .child(
                div()
                    .size_full()
                    .when(self.linked.is_some(), |lines| {
                        // A click at the caret leaves the selection unchanged.
                        lines.on_mouse_down(MouseButton::Left, cx.listener(|view, _, _, cx| view.clear_link(cx)))
                    })
                    .child(lines),
            )
            .children(crate::finding::find_bar(self, cx))
    }
}
