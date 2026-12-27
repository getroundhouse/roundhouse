use gpui_kit::component::h_flex;
use gpui_kit::{App, Div, Styled as _};
use look::Shaped as _;

/// Holds something to copy, with its copy button at the end.
pub(super) fn copyable(cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .pl(look::Space::Medium)
        .pr(look::Space::XSmall)
        .py(look::Space::XSmall)
        .gap(look::Space::Small)
        .corners(look::Corner::Control)
        .border(look::EDGE)
        .border_color(colors.edge)
        .bg(colors.inset)
}
