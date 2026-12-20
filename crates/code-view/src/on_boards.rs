//! Line ranges in a file or a diff. The editor supplies the height of each wrapped line.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{LineDecoration, LineDecorationProvider, RopeExt as _};
use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Context, IntoElement as _, ParentElement as _, Pixels, Styled as _, Window, div};
use look::{IconSizing as _, Shaped as _};

use crate::feed::Tints;
use crate::{CodeView, Numbers, Tint};

impl CodeView {
    pub fn preview_source(&mut self, rows: Range<usize>, selected: bool, cx: &mut Context<Self>) {
        let side = &self.sides[0];
        side.editor.update(cx, |editor, cx| {
            let start = editor.text().line_start_offset(rows.start);
            let end = if selected { editor.text().line_end_offset(rows.end - 1) } else { start };
            editor.set_selected_range(start..end, cx);
            editor.scroll_to_line_at(rows.start, 0.2, cx);
        });
        if selected {
            return;
        }
        side.tints.set_provider(Rc::new(Wash(rows.clone())), cx);
        let editor = side.editor.clone();
        let bar = Rc::new(move |_, row, _, _: &mut Window, cx: &mut App| {
            if !rows.contains(&row) {
                return None;
            }
            let height = editor.read(cx).row_bounds(row)?.size.height;
            Some(div().w(look::TAB_LINE).h(height).bg(look::colors(cx).brand).into_any_element())
        });
        self.control_lines_with(bar, cx);
    }

    pub fn preview_comment(&mut self, column: usize, rows: Range<usize>, dragging: bool, cx: &mut Context<Self>) {
        let side = &mut self.sides[column];
        let feed = Rc::make_mut(&mut side.feed);
        let Numbers::Given(gutter) = &mut feed.numbers else { panic!("a diff has line numbers") };
        // The draft marks its last line. Keep the change colour across the whole range instead.
        feed.tints.retain_mut(|(row, tint)| {
            if rows.contains(row) && *tint == Tint::Marked {
                let Some(change) = gutter.signs[*row] else { return false };
                *tint = Tint::Changed(change);
            }
            true
        });
        gutter.signs[rows.clone()].fill(None);
        side.tints.set_provider(Rc::new(Tints(side.feed.clone())), cx);
        let editor = side.editor.clone();
        let bar = Rc::new(move |side, row, _, window: &mut Window, cx: &mut App| {
            if side != column || !rows.contains(&row) {
                return None;
            }
            let editor = editor.read(cx);
            let bounds = editor.row_bounds(row)?;
            // A wrap on the other side of the diff can add space before the next line.
            let height = if rows.contains(&(row + 1)) {
                editor.row_bounds(row + 1).map_or(bounds.size.height, |next| next.top() - bounds.top())
            } else {
                bounds.size.height
            };
            Some(gutter_mark(row, &rows, height, dragging, window, cx))
        });
        self.control_lines_with(bar, cx);
    }
}

fn gutter_mark(
    row: usize,
    rows: &Range<usize>,
    height: Pixels,
    dragging: bool,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let first = dragging && row == rows.start;
    let last = dragging && row + 1 == rows.end;
    let colors = look::colors(cx);
    let line = look::CodeLines::File.height(window);
    let button = look::Space::Large.size();
    let mark = div()
        .relative()
        .flex()
        .justify_center()
        .w(look::Space::XLarge)
        .h(height)
        .when(rows.len() > 1, |area| {
            area.child(
                div()
                    .w(look::TAB_LINE)
                    .h_full()
                    .when(first, |bar| bar.pt(line / 2.0))
                    .when(last && height <= line, |bar| bar.pb(line / 2.0))
                    .child(div().size_full().bg(colors.brand)),
            )
        })
        .when(first || last, |area| {
            area.child(
                div()
                    .absolute()
                    .top((line - button) / 2.0)
                    .size(button)
                    .flex()
                    .items_center()
                    .justify_center()
                    .corners(look::Corner::InlineControl)
                    .bg(colors.main)
                    .text_color(colors.on_main)
                    .child(Icon::new(IconName::Plus).sized(look::IconSize::Small, window)),
            )
        });
    div().size_full().flex().justify_end().child(mark).into_any_element()
}

struct Wash(Range<usize>);

impl LineDecorationProvider for Wash {
    fn line_decorations(&self, visible: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let tint = look::Strength::Soft.of(look::colors(cx).brand);
        (self.0.start.max(visible.start)..self.0.end.min(visible.end))
            .map(|row| LineDecoration::new(row).with_background(tint))
            .collect()
    }
}
