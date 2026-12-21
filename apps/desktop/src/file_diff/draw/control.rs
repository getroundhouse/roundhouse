use gpui_kit::component::{Icon, IconName};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    Styled as _, TestSupportExt as _, WeakEntity, Window, div,
};
use look::{Hand as _, IconSizing as _, Shaped as _};
use protocol::model::DiffSide;

use super::super::FileDiff;
use super::super::feed::Before;

/// The hit target takes the full line height, even when two neighbouring buttons leave only a short connector.
pub(in super::super) fn add_button(
    (column, row): (usize, usize),
    shown: bool,
    view: WeakEntity<FileDiff>,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let diff = view.upgrade()?;
    let diff = diff.read(cx);
    let drawn = diff.between.borrow();
    let lines = drawn.at.get(column)?;
    let (side, line) = lines.get(row)?.at()?;
    let name = match side {
        DiffSide::Old => "old",
        DiffSide::New | DiffSide::Unknown => "new",
    };
    let marked = diff.marked(column, row);
    let dragging = diff.drag.filter(|d| d.column == column);
    let first = dragging.is_some_and(|d| row == *d.rows().start());
    let last = dragging.is_some_and(|d| row == *d.rows().end());
    let plus = first || last || (shown && diff.drag.is_none() && !marked);
    let connector = if marked && !(first && last) {
        let viewer = diff.viewer.as_ref()?.read(cx);
        let bounds = viewer.row_bounds(column, row, cx)?;
        // A wrap on the other side can add room before the next line. Leave comment bands clear.
        let height =
            if lines.get(row + 1).is_some_and(|next| next.before == Before::Line) && diff.marked(column, row + 1) {
                viewer.row_bounds(column, row + 1, cx).map_or(bounds.size.height, |next| next.top() - bounds.top())
            } else {
                bounds.size.height
            };
        Some(bar(height, first, last, window, cx))
    } else {
        None
    };
    let button = div()
        .id(ElementId::Name(format!("add-comment-{name}-{line}").into()))
        .test_support()
        .relative()
        .w(look::Space::XLarge)
        .h(look::CodeLines::File.height(window))
        .flex()
        .justify_center()
        .hand()
        .children(connector)
        .when(plus, |area| {
            let writing = diff.drag.is_none()
                && diff.draft.as_ref().is_some_and(|draft| {
                    let at = &draft.position;
                    at.range.is_none() && Some(&at.path) == diff.path.as_ref() && (at.side, at.line) == (side, line)
                });
            area.child(handle(writing, window, cx))
        })
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            let _ = view.update(cx, |diff, cx| diff.press_plus((column, row), window, cx));
            window.prevent_default();
            cx.stop_propagation();
        });
    Some(div().size_full().flex().justify_end().child(button).into_any_element())
}

fn bar(height: Pixels, first: bool, last: bool, window: &Window, cx: &App) -> gpui_kit::Div {
    let line = look::CodeLines::File.height(window);
    div()
        .w(look::TAB_LINE)
        .h(height)
        .when(first, |bar| bar.pt(line / 2.0))
        .when(last && height <= line, |bar| bar.pb(line / 2.0))
        .child(div().size_full().bg(look::colors(cx).brand))
}

fn handle(writing: bool, window: &Window, cx: &App) -> gpui_kit::Div {
    let colors = look::colors(cx);
    let line = look::CodeLines::File.height(window);
    let (button, corner) =
        if writing { (line, look::Corner::Control) } else { (look::Space::Large.size(), look::Corner::InlineControl) };
    div()
        .absolute()
        .top((line - button) / 2.0)
        .when(writing, gpui_kit::Styled::right_0)
        .size(button)
        .flex()
        .items_center()
        .justify_center()
        .corners(corner)
        .bg(colors.main)
        .text_color(colors.on_main)
        .child(Icon::new(IconName::Plus).sized(look::IconSize::Small, window))
}
