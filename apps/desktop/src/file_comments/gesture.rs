//! Only the drag uses screen rows. On release, keep the file's line numbers so the range
//! survives edits, folding, a change of layout or opening the comment on another machine.

use std::ops::RangeInclusive;

use client_ui::diff::feed::{Before, CommentLine};
use gpui_kit::{
    Context, DispatchPhase, Focusable as _, IntoElement, KeyDownEvent, MouseButton, MouseMoveEvent, MouseUpEvent,
    Pixels, Styled as _, Window, canvas,
};
use protocol::model::{CommentRange, DiffSide, LineSpan};

use super::{Comments, LineAt};

#[derive(Clone, Copy)]
pub(super) struct Drag {
    pub(super) column: usize,
    anchor: usize,
    head: usize,
}

impl Drag {
    pub(super) fn rows(self) -> RangeInclusive<usize> {
        self.anchor.min(self.head)..=self.anchor.max(self.head)
    }
}

fn span(mut numbers: impl DoubleEndedIterator<Item = u32>) -> Option<LineSpan> {
    let first = numbers.next()?;
    Some(LineSpan { first, last: numbers.next_back().unwrap_or(first) })
}

fn selected(lines: &[CommentLine], split: bool, column: usize) -> Option<(DiffSide, u32, Option<CommentRange>)> {
    let last = *lines.last()?;
    if lines.len() == 1 {
        let (side, line) = last.at()?;
        return Some((side, line, None));
    }
    let context = lines.iter().any(|row| row.old.is_some() && row.new.is_some());
    let (side, line, old, new) = if split && column == 0 {
        (DiffSide::Old, last.old?, span(lines.iter().filter_map(|r| r.old)), None)
    } else {
        let (side, line) = last.at()?;
        let old = span(lines.iter().filter(|r| r.new.is_none()).filter_map(|r| r.old));
        (side, line, old, span(lines.iter().filter_map(|r| r.new)))
    };
    Some((side, line, Some(CommentRange { old, new, context })))
}

impl Comments {
    pub(super) fn press_plus(&mut self, (column, row): (usize, usize), window: &mut Window, cx: &mut Context<Self>) {
        if self.block(super::saving::Blocked::Plus(column, row), cx) {
            return;
        }
        self.drag = Some(Drag { column, anchor: row, head: row });
        if let Some(shown) = &self.shown {
            shown.viewer.update(cx, code_view::CodeView::clear_link);
            // While dragging, Escape belongs to the gutter and the file mustn't take edits.
            window.focus(&self.focus, cx);
        }
        self.repaint_drag(cx);
    }

    fn repaint_drag(&self, cx: &mut Context<Self>) {
        if let Some(shown) = &self.shown {
            shown.viewer.update(cx, |_, cx| cx.notify());
        }
    }

    pub(crate) fn marked(&self, column: usize, row: usize) -> bool {
        if let Some(drag) = self.drag {
            return drag.column == column && drag.rows().contains(&row);
        }
        let Some(at) = self.draft.as_ref().map(|draft| &draft.position) else { return false };
        let Some(drawn) = &self.shown else { return false };
        let Some(range) = at.range.filter(|_| at.path == drawn.path) else { return false };
        let Some(line) = drawn.line(column, row) else { return false };
        let split = drawn.columns.as_ref().is_some_and(|s| s.len() == 2);
        let old = (!split || column == 0) && range.old.zip(line.old).is_some_and(|(span, n)| span.contains(n));
        let new = (!split || column == 1) && range.new.zip(line.new).is_some_and(|(span, n)| span.contains(n));
        old || new
    }

    fn follow(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else { return };
        let Some(shown) = &self.shown else { return };
        let Some(target) = shown.viewer.read(cx).row_at_height(drag.column, y, cx) else { return };
        let Some(columns) = &shown.columns else {
            self.move_head(drag, target, cx);
            return;
        };
        let Some(lines) = columns.get(drag.column) else { return };
        let mut head = drag.head;
        while head < target && lines.get(head + 1).is_some_and(|line| line.before != Before::Fold) {
            head += 1;
        }
        while head > target && lines[head].before != Before::Fold {
            head -= 1;
        }
        self.move_head(drag, head, cx);
    }

    fn move_head(&mut self, drag: Drag, head: usize, cx: &mut Context<Self>) {
        if head != drag.head {
            self.drag = Some(Drag { head, ..drag });
            self.repaint_drag(cx);
        }
    }

    fn release(&mut self, y: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        self.follow(y, cx);
        let Some(drag) = self.drag.take() else { return };
        self.repaint_drag(cx);
        let Some(shown) = &self.shown else { return };
        let path = shown.path.clone();
        let at = if let Some(columns) = &shown.columns {
            columns
                .get(drag.column)
                .and_then(|lines| lines.get(drag.rows()))
                .and_then(|slice| selected(slice, columns.len() == 2, drag.column))
        } else {
            let (first, last) = drag.rows().into_inner();
            let (Ok(first), Ok(last)) = (u32::try_from(first + 1), u32::try_from(last + 1)) else { return };
            let range = (last != first).then_some(CommentRange {
                old: None,
                new: Some(LineSpan { first, last }),
                context: false,
            });
            Some((DiffSide::New, last, range))
        };
        let Some((side, line, range)) = at else { return };
        if range.is_some() && !self.review.read(cx).source().0.comment_ranges() {
            cx.emit(super::CommentsEvent::Error("Update the hub to comment on several lines".into()));
            return;
        }
        self.start_comment(LineAt { path, side, line, range }, window, cx);
    }

    pub(super) fn cancel_drag(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && self.blocked.take().is_some() {
            cx.notify();
            window.prevent_default();
            cx.stop_propagation();
        } else if event.keystroke.key == "escape" && self.drag.take().is_some() {
            self.repaint_drag(cx);
            if let Some(shown) = &self.shown {
                window.focus(&shown.viewer.focus_handle(cx), cx);
            }
            window.prevent_default();
            cx.stop_propagation();
        }
    }

    /// Capture the release even over the code, the opposite column or outside the diff.
    pub(super) fn observe_drag(cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                let moving = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && moving.upgrade().is_some_and(|v| v.read(cx).drag.is_some()) {
                        let _ = moving.update(cx, |diff, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                diff.follow(event.position.y, cx);
                            } else {
                                diff.drag = None;
                                diff.repaint_drag(cx);
                            }
                        });
                        cx.stop_propagation();
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && view.upgrade().is_some_and(|v| v.read(cx).drag.is_some())
                    {
                        let _ = view.update(cx, |diff, cx| diff.release(event.position.y, window, cx));
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
    }
}
