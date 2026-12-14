use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{Corner, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Type, Typeset as _};

const SHOW: &str = "Show Performance Stats";

pub fn performance_setting() -> Undecided {
    Undecided::new(|window, cx| {
        let colors = look::colors(cx);
        let action = look::list_row("show-performance-stats", RowSize::Large)
            .button(SHOW)
            .child(Icon::new(IconName::Activity).sized(IconSize::Regular, window).text_color(colors.text_muted))
            .child(SHOW);
        v_flex()
            .w_full()
            .gap(Space::Small)
            .typeset(Type::Detail, window)
            .text_color(colors.text_faint)
            .child("Developer")
            .child(div().w_full().corners(Corner::Card).bg(colors.inset).text_color(colors.text).child(action))
            .child("Watch frame times, network traffic and requests.")
            .child("Double-tap with four fingers to show stats anywhere in Roundhouse.")
            .into_any_element()
    })
}
