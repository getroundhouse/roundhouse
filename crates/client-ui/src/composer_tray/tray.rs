//! The shared tray frame docked above a chat's composer on desktop and handheld.

use gpui_kit::component::v_flex;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, div};
use look::{Lined as _, Reach, Shaped as _};

/// Maximum height of a tray's scrolling rows, so a long queue or checklist never pushes the composer out of view.
pub const TRAY_ROWS_MOST_HEIGHT: f32 = 200.;

/// Wraps one or more tray sections docked above the composer, separated by a horizontal rule when stacked. Returns
/// `None` when there are no sections to draw.
pub fn composer_tray(sections: Vec<AnyElement>, cx: &App) -> Option<AnyElement> {
    if sections.is_empty() {
        return None;
    }
    let colors = look::colors(cx);
    let children = separated(sections, cx);
    let tray = match Reach::now() {
        Reach::Desk => v_flex()
            .mx(look::Space::Medium)
            .corners_top(look::Corner::Card)
            .overflow_hidden()
            .border(look::EDGE)
            .border_b_0()
            .border_color(colors.edge)
            .bg(colors.pane)
            .children(children),
        Reach::Handheld => v_flex().w_full().flex_none().bg(colors.sidebar).line_over(cx).children(children),
    };
    Some(tray.into_any_element())
}

/// Stacks `sections` top to bottom with a 1 px rule above every section after the first.
fn separated(sections: Vec<AnyElement>, cx: &App) -> Vec<AnyElement> {
    sections
        .into_iter()
        .enumerate()
        .map(
            |(index, section)| {
                if index == 0 { section } else { div().w_full().line_over(cx).child(section).into_any_element() }
            },
        )
        .collect()
}
