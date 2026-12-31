//! Lay out from the tick under the pointer in both directions. Even the first visit to a long chat only
//! measures the prompts in sight. The real list stays laid out underneath, including its reading position.
use std::rc::Rc;

use client_ui::chat_column;
use gpui_kit::{
    AnyElement, App, AvailableSpace, Bounds, Hsla, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
    Role, Size, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, px, size,
};
use look::{LineText, Space};

use super::super::hover::Hover;
use super::super::position::Position;
use super::super::ticks::shown;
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
            let touch = rows.jumps.hover.read(cx).touch;
            let pane = Pane { bounds, right: bounds.center().x + column / 2.0, lines, rows, chat, amount, touch };
            pane.place(window, cx)
        },
        |bounds, (mut elements, fades), window, cx| {
            for el in &mut elements {
                el.paint(window, cx);
            }
            fades.paint(bounds, window, cx);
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
    touch: bool,
}

struct Row {
    index: usize,
    size: Size<Pixels>,
    element: AnyElement,
}

impl Pane {
    fn measure(&self, index: usize, pos: Position, y: Pixels, window: &mut Window, cx: &mut App) -> Row {
        let active = !pos.latest && index == pos.focus;
        let row = self.rows.row(&self.lines[index], active, window, cx);
        let mut element = if self.touch && index != pos.focus {
            let edge = self.bounds.size.height / 2.0 - y.abs();
            div().opacity((edge / px(100.0)).clamp(0.25, 1.0)).child(row).into_any_element()
        } else {
            row
        };
        let size = element.layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MinContent), window, cx);
        Row { index, size, element }
    }

    fn place(&self, window: &mut Window, cx: &mut App) -> (Vec<AnyElement>, Fades) {
        let hover = &self.rows.jumps.hover;
        let mut pos = hover.read(cx).pos;
        let delta = hover.read(cx).pending_scroll;
        if delta != px(0.0) {
            self.scroll(&mut pos, delta, window, cx);
            if self.touch {
                pos.focus = pos.anchor;
            }
        }
        let mut visible = self.visible(pos, window, cx);
        if !self.touch {
            self.bound(pos, &mut visible, window, cx);
        }
        let hits = self.hits(&mut visible);
        let fades = if self.touch { Fades::default() } else { Fades::at(self.bounds, &visible, pos.count) };
        let before = (!pos.latest).then_some(pos.focus);
        hover.update(cx, |h, cx| {
            let limit = Space::XLarge.size().min(self.bounds.size.height / 2.0).max(px(1.0));
            h.cut = (fades.top / limit, fades.bottom / limit);
            h.hits = hits;
            if delta != px(0.0) {
                // Scrolling moves rows under a stationary pointer. Hit-test after clamping both ends.
                if self.touch {
                    pos.first = shown(pos.count, pos.anchor).start;
                } else {
                    pos.first = first_tick(&visible, pos);
                    pos.focus_row(h.hit(window.mouse_position()).unwrap_or(pos.anchor));
                }
                h.pos = pos;
                h.pending_scroll = px(0.0);
                cx.notify();
            }
        });
        let mut elements = Vec::new();
        for (mut row, y) in visible {
            // Selection changes only the colours. Redraw just those two rows in this frame.
            if !pos.latest && before != Some(pos.focus) && (Some(row.index) == before || row.index == pos.focus) {
                row = self.measure(row.index, pos, pos.y, window, cx);
            }
            row.element.prepaint_at(point(self.right - row.size.width, y), window, cx);
            elements.push(row.element);
        }
        (elements, fades)
    }

    /// Stop at the measured edge of the first or last row. If that brings more rows into view,
    /// lay out from the edge that stopped us. The ticks still follow the chosen prompt.
    fn bound(&self, mut pos: Position, visible: &mut Vec<(Row, Pixels)>, window: &mut Window, cx: &mut App) {
        let edge = self.bounds.size.height / 2.0 - chat_column::top(window).size();
        let Some((first, top)) = visible.first() else { return };
        let Some((last, y)) = visible.last() else { return };
        let bottom = *y + last.size.height;
        if first.index == 0 && *top > -edge && last.index + 1 < pos.count {
            pos.anchor = 0;
            pos.y = -edge + first.size.height / 2.0;
            *visible = self.visible(pos, window, cx);
        } else if last.index + 1 == pos.count && bottom < edge && first.index > 0 {
            pos.anchor = last.index;
            pos.y = edge - last.size.height / 2.0;
            *visible = self.visible(pos, window, cx);
        }
        // Once we have both ends, we can shift the rows together. If they fit, the top takes priority.
        if visible.len() == pos.count {
            let top = visible[0].1;
            let (last, y) = &visible[pos.count - 1];
            let shift = (edge - (*y + last.size.height)).max(px(0.0)).min(-edge - top);
            for (_, y) in visible {
                *y += shift;
            }
        }
    }

    fn visible(&self, pos: Position, window: &mut Window, cx: &mut App) -> Vec<(Row, Pixels)> {
        let half = self.bounds.size.height / 2.0;
        let mut measure = |i, y| self.measure(i, pos, y, window, cx);
        let anchor = measure(pos.anchor, pos.y);
        let room = (half - anchor.size.height / 2.0 - Space::Small.size()).max(px(0.0));
        let y = if self.touch { pos.y } else { pos.y.clamp(-room, room) };
        let anchor_top = y - anchor.size.height / 2.0;
        let mut top = anchor_top;
        let mut bottom = top + anchor.size.height;
        let mut visible = Vec::new();
        for i in (0..pos.anchor).rev() {
            top -= Space::Small.size();
            if top < -half {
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
            if bottom > half {
                break;
            }
            let row = measure(i, bottom);
            let y = bottom;
            bottom += row.size.height;
            visible.push((row, y));
        }
        visible
    }

    /// Convert the folded offsets to window coordinates for both hit testing and drawing.
    fn hits(&self, visible: &mut [(Row, Pixels)]) -> Vec<(usize, Bounds<Pixels>)> {
        let mut hits = Vec::with_capacity(visible.len());
        for (row, top) in visible {
            let folded = self.bounds.center().y + *top;
            *top = if self.amount >= 1.0 {
                folded
            } else {
                let height = self.bounds.size.height;
                let normal =
                    self.bounds.top() + self.chat.row_y(self.lines[row.index].row).clamp(-height, height * 2.0);
                normal + (folded - normal) * self.amount
            };
            let origin = point(self.right - row.size.width, *top);
            hits.push((row.index, Bounds::new(origin, row.size)));
        }
        hits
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
        let mut height = self.measure(pos.anchor, *pos, pos.y, window, cx).size.height;
        while pos.y * dir < -height / 2.0 {
            let next = if down { pos.anchor + 1 } else { pos.anchor.saturating_sub(1) };
            if next == pos.anchor || next == pos.count {
                break;
            }
            let other = self.measure(next, *pos, pos.y, window, cx).size.height;
            pos.y += ((height + other) / 2.0 + Space::Small.size()) * dir;
            pos.anchor = next;
            height = other;
        }
        if self.touch && pos.anchor == 0 {
            pos.y = pos.y.min(self.bounds.size.height * 0.22);
        }
        if self.touch && pos.anchor + 1 == pos.count {
            pos.y = pos.y.max(-self.bounds.size.height * 0.22);
        }
    }
}

/// Centre the strip on the visible rows. Pin it to either end when that end is in view.
fn first_tick(visible: &[(Row, Pixels)], pos: Position) -> usize {
    let (Some((first, _)), Some((last, _))) = (visible.first(), visible.last()) else { return pos.first };
    let middle = first.index + (last.index - first.index).div_ceil(2);
    if first.index == 0 {
        0
    } else if last.index + 1 == pos.count {
        pos.count - pos.slots()
    } else {
        shown(pos.count, middle).start
    }
}

/// Paint over the rows, below the ticks. As the first or last row comes fully into view,
/// shorten the fade with the remaining overhang so it disappears without a jump.
#[derive(Default)]
struct Fades {
    top: Pixels,
    bottom: Pixels,
}

impl Fades {
    fn at(bounds: Bounds<Pixels>, visible: &[(Row, Pixels)], count: usize) -> Self {
        let Some((first, top)) = visible.first() else { return Self::default() };
        let Some((last, y)) = visible.last() else { return Self::default() };
        let limit = Space::XLarge.size().min(bounds.size.height / 2.0);
        let depth = |more: bool, clipped: Pixels| if more { limit } else { clipped.clamp(px(0.0), limit) };
        Self {
            top: depth(first.index > 0, bounds.top() - *top),
            bottom: depth(last.index + 1 < count, *y + last.size.height - bounds.bottom()),
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &App) {
        let pane = look::colors(cx).pane;
        for (y, height, angle) in [(bounds.top(), self.top, 180.0), (bounds.bottom() - self.bottom, self.bottom, 0.0)] {
            if height <= px(0.0) {
                continue;
            }
            let area = Bounds::new(point(bounds.left(), y), size(bounds.size.width, height));
            let fade =
                linear_gradient(angle, linear_color_stop(pane, 0.0), linear_color_stop(Hsla { a: 0.0, ..pane }, 1.0));
            window.paint_quad(fill(area, fade));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_edge_with_more_of_the_outline_beyond_it_fades() {
        let pane = Bounds::new(point(px(0.0), px(80.0)), size(px(400.0), px(108.0)));
        let row = |index, top| {
            let row = Row { index, size: size(px(120.0), px(50.0)), element: div().into_any_element() };
            (row, px(top))
        };
        let depths = |rows: [(Row, Pixels); 2], count| {
            let fades = Fades::at(pane, &rows, count);
            (fades.top, fades.bottom)
        };
        let none = px(0.0);
        let full = Space::XLarge.size();
        assert_eq!(depths([row(0, 80.0), row(1, 138.0)], 2), (none, none));
        assert_eq!(depths([row(0, 80.0), row(1, 138.0)], 3), (none, full));
        assert_eq!(depths([row(1, 80.0), row(2, 138.0)], 3), (full, none));
        assert_eq!(depths([row(1, 80.0), row(2, 138.0)], 4), (full, full));
        assert_eq!(depths([row(0, 73.0), row(1, 131.0)], 3), (px(7.0), full));
        assert_eq!(depths([row(1, 87.0), row(2, 145.0)], 3), (full, px(7.0)));
    }
}
