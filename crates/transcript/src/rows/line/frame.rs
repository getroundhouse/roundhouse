//! The frame a line is drawn in and the mark that leads it, which a call's line shares with the lines that aren't a
//! call's, such as the line for background tasks at the chat's end and what went wrong under a call.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled, Window, div,
};
use look::{Hand as _, IconSizing as _, Shaped as _};

pub(in crate::rows) const ICON: look::IconSize = look::IconSize::Large;
/// A small row, so calls in a row read as a list.
pub(in crate::rows) const SIZE: look::RowSize = look::RowSize::Small;
const GROUP: &str = "tool-line";

pub(super) fn frame(window: &Window) -> Div {
    h_flex().h(SIZE.height(window)).gap(look::Space::Small).overflow_hidden().whitespace_nowrap()
}

/// A line on a compact layout's rows: `lead` and `action` on the first row, beside `first`, and `under` on the rows
/// under it, so what's under is never cut off for what the first row names.
pub(in crate::rows) fn on_two_rows<F: ParentElement + Styled>(
    frame: F,
    lead: impl IntoElement,
    first: impl IntoElement,
    under: Option<AnyElement>,
    action: Option<AnyElement>,
    window: &Window,
) -> F {
    let first_row = || h_flex().h(SIZE.height(window)).flex_none();
    let body = v_flex().flex_1().min_w_0().child(first).children(under);
    let frame = frame.h_auto().items_start().child(first_row().child(lead)).child(body);
    match action {
        Some(action) => frame.child(first_row().child(action)),
        None => frame,
    }
}

/// A tool call's line is one, and so is the line for several background tasks at the chat's end.
pub(in crate::rows) fn opening(
    id: ElementId,
    label: SharedString,
    open: bool,
    on_click: impl Fn(&mut App) + 'static,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let hover = look::colors(cx).line_hover;
    frame(window)
        .id(id)
        .group(GROUP)
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .mx(-look::Space::Small.size())
        .px(look::Space::Small)
        .corners(look::Corner::Control)
        .hand()
        .hover(move |d| d.bg(hover))
        .on_click(move |_, _, cx| on_click(cx))
}

/// It turns into the way to open or close the line while it's hovered.
pub(in crate::rows) fn lead(mark: impl IntoElement, width: Pixels, open: bool, window: &Window, cx: &App) -> Div {
    let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
    let layer = || div().absolute().top_0().left_0();
    div().relative().flex_none().size(width).child(layer().group_hover(GROUP, Styled::invisible).child(mark)).child(
        layer()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .invisible()
            .group_hover(GROUP, Styled::visible)
            .child(Icon::new(chevron).sized(ICON, window).text_color(look::colors(cx).text)),
    )
}

/// Its place is as wide as a mark beside text, as the working line's and a task's are, so their words line up.
pub(in crate::rows) fn still_icon(kind: IconName, window: &Window, cx: &App) -> Div {
    div().flex_none().size(look::Size::Inline.width(window)).child(glyph(kind, window, cx))
}

pub(super) fn glyph(kind: IconName, window: &Window, cx: &App) -> Icon {
    Icon::new(kind).sized(ICON, window).text_color(look::colors(cx).text_faint)
}
