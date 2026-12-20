use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement, Styled as _, Window, div};
use look::{Corner, Shaped as _, Space, Type, Typeset as _};

pub fn restore_panel(button: impl gpui_kit::IntoElement, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let explanation =
        v_flex().flex_1().gap(Space::XSmall).child(div().emphasis().child("This workspace is read-only")).child(
            div()
                .typeset(Type::Detail, window)
                .text_color(colors.text_muted)
                .child("Restoring gives you a fresh working environment with the same branch and chats."),
        );
    let place = h_flex()
        .w_full()
        .gap(Space::Large)
        .p(Space::Large)
        .corners(Corner::Card)
        .bg(colors.inset)
        .border(look::EDGE)
        .border_color(colors.control_edge)
        .child(explanation)
        .child(button);
    crate::around_column(place).flex_none().pb(Space::Large).pt(crate::ABOVE_THE_COMPOSER)
}
