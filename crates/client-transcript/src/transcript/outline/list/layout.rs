//! Lay out from the tick under the pointer in both directions. Even the first visit to a long chat only
//! measures the prompts in sight. The real list stays laid out underneath, including its reading position.
use std::rc::Rc;

use client_ui::chat_column;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Role,
    Size, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, point, px, size,
};
use look::{LineText, Space};

use super::super::hover::Hover;
use super::super::position::Position;
use super::super::ticks::{MOST_TICKS, shown};
use super::super::{Jumps, Line};
use super::prompt_rows::Rows;
use crate::TranscriptList;

pub(in super::super) fn draw(
    lines: Rc<[Line]>,
    jumps: Jumps,
    text: LineText,
    chat: TranscriptList,
    amount: f32,
    open: bool,
) -> AnyElement {
    let hover = jumps.hover.clone();
    let rows = canvas(
        move |bounds, window, cx| {
            let column = chat_column::width(bounds.size.width);
            let rows = Rows { jumps, text, width: column * chat_column::PROMPT_SHARE };
            let pane = Pane { bounds, right: bounds.center().x + column / 2.0, lines, rows, chat, amount };
            pane.place(window, cx)
        },
        |_, mut elements, window, cx| {
            for el in &mut elements {
                el.paint(window, cx);
            }
        },
    )
    .size_full();
    let pane = div().absolute().inset_0().overflow_hidden().opacity(amount).child(rows);
    if !open {
        return pane.into_any_element();
    }
    pane.id("outline-list")
        .role(Role::ListBox)
        .aria_label("Jump to a prompt or a compaction")
        .occlude()
        .on_click(move |_, _, cx| hover.update(cx, Hover::close))
        .test_support()
        .into_any_element()
}

struct Pane {
    bounds: Bounds<Pixels>,
    right: Pixels,
    lines: Rc<[Line]>,
    rows: Rows,
    chat: TranscriptList,
    amount: f32,
}

struct Row {
    index: usize,
    size: Size<Pixels>,
    element: AnyElement,
}

impl Pane {
    fn measure(&self, index: usize, focus: usize, y: Pixels, window: &mut Window, cx: &mut App) -> Row {
        let edge = self.bounds.size.height / 2.0 - y.abs();
        let opacity = if focus == index { 1.0 } else { (edge / px(100.0)).clamp(0.25, 1.0) };
        let row =
            self.rows.row(&self.lines[index], index == focus && !self.rows.jumps.hover.read(cx).pos.latest, window, cx);
        let mut element = div().opacity(opacity).child(row).into_any_element();
        let size = element.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MinContent), window, cx);
        Row { index, size, element }
    }

    fn place(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let hover = &self.rows.jumps.hover;
        let mut pos = hover.read(cx).pos;
        let delta = hover.read(cx).pending_scroll;
        if delta != px(0.0) {
            self.scroll(&mut pos, delta, window, cx);
            hover.update(cx, |h, cx| {
                h.pos = pos;
                h.pending_scroll = px(0.0);
                cx.notify();
            });
        }
        let half = self.bounds.size.height / 2.0;
        let touch = hover.read(cx).touch;
        let short = !touch && pos.count <= MOST_TICKS;
        // A short list may sit entirely at the top, so its edges don't fade as the pointer moves.
        let mut measure = |i, y| self.measure(i, pos.focus, if short { px(0.0) } else { y }, window, cx);
        let anchor = measure(pos.anchor, pos.y);
        let room = (half - anchor.size.height / 2.0 - Space::Small.size()).max(px(0.0));
        let y = if touch { pos.y } else { pos.y.clamp(-room, room) };
        let anchor_top = y - anchor.size.height / 2.0;
        let mut top = anchor_top;
        let mut bottom = top + anchor.size.height;
        let mut visible = Vec::new();
        for i in (0..pos.anchor).rev() {
            top -= Space::Small.size();
            if !short && top < -half {
                break;
            }
            let row = measure(i, top);
            top -= row.size.height;
            visible.push((row, top));
        }
        visible.reverse();
        visible.push((anchor, anchor_top));
        for i in pos.anchor + 1..pos.count {
            bottom += Space::Small.size();
            if !short && bottom > half {
                break;
            }
            let row = measure(i, bottom);
            let y = bottom;
            bottom += row.size.height;
            visible.push((row, y));
        }
        if short {
            // If every prompt fits, only the highlight needs to move.
            let margin = chat_column::top(window).size();
            if bottom - top <= self.bounds.size.height - margin * 2.0 {
                for (_, y) in &mut visible {
                    *y += margin - half - top;
                }
            } else {
                visible.retain(|(row, y)| *y <= half && *y + row.size.height >= -half);
            }
        }
        self.prepaint(visible, window, cx)
    }

    fn prepaint(&self, visible: Vec<(Row, Pixels)>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let mut hits = Vec::new();
        let mut elements = Vec::new();
        for (mut row, top) in visible {
            let folded = self.bounds.center().y + top;
            let y = if self.amount >= 1.0 {
                folded
            } else {
                let height = self.bounds.size.height;
                let normal =
                    self.bounds.top() + self.chat.row_y(self.lines[row.index].row).clamp(-height, height * 2.0);
                normal + (folded - normal) * self.amount
            };
            let origin = point(self.right - row.size.width, y);
            row.element.prepaint_at(origin, window, cx);
            hits.push((row.index, Bounds::new(origin, row.size).dilate(Space::XSmall.size())));
            elements.push(row.element);
        }
        self.rows.jumps.hover.update(cx, |h, _| h.hits = hits);
        elements
    }

    /// Transfer the anchor to its neighbour as it passes the middle. Skip very large wheel deltas in one go.
    fn scroll(&self, pos: &mut Position, delta: Pixels, window: &mut Window, cx: &mut App) {
        let down = delta < px(0.0);
        let dir = if down { 1.0 } else { -1.0 };
        pos.y += delta;
        if delta.abs() > self.bounds.size.height * 3.0 {
            let skip = usize::try_from((delta.abs() / 60.0).to_i32()).unwrap_or(pos.count);
            pos.anchor =
                if down { pos.anchor.saturating_add(skip).min(pos.count - 1) } else { pos.anchor.saturating_sub(skip) };
            pos.y = px(0.0);
        }
        let mut height = self.measure(pos.anchor, pos.focus, pos.y, window, cx).size.height;
        while pos.y * dir < -height / 2.0 {
            let next = if down { pos.anchor + 1 } else { pos.anchor.saturating_sub(1) };
            if next == pos.anchor || next == pos.count {
                break;
            }
            let other = self.measure(next, pos.focus, pos.y, window, cx).size.height;
            pos.y += ((height + other) / 2.0 + Space::Small.size()) * dir;
            pos.anchor = next;
            height = other;
        }
        if pos.anchor == 0 {
            pos.y = pos.y.min(self.bounds.size.height * 0.22);
        }
        if pos.anchor + 1 == pos.count {
            pos.y = pos.y.max(-self.bounds.size.height * 0.22);
        }
        pos.focus = pos.anchor;
        pos.first = shown(pos.count, pos.anchor).start;
    }
}
