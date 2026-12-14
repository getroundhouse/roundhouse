use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{AnyElement, App, ClickEvent, IntoElement as _, ParentElement as _, Styled as _, Window, div};
use look::{Corner, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Type, Typeset as _};

const SHOW: &str = "Show Performance Stats";

pub fn setting(window: &Window, cx: &App, open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let colors = look::colors(cx);
    let action = look::list_row("show-performance-stats", RowSize::Large)
        .button(SHOW)
        .on_click(open)
        .child(Icon::new(IconName::Activity).sized(IconSize::Regular, window).text_color(colors.text_muted))
        .child(SHOW);
    v_flex()
        .w_full()
        .mt(Space::Small)
        .gap(Space::Small)
        .typeset(Type::Detail, window)
        .text_color(colors.text_faint)
        .child("Developer")
        .child(div().w_full().corners(Corner::Card).bg(colors.inset).text_color(colors.text).child(action))
        .child("Watch frame times, network traffic and requests.")
        .child("Double-tap with four fingers to show stats anywhere in Roundhouse.")
        .into_any_element()
}
