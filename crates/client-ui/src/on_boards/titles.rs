use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{IntoElement as _, ParentElement as _, Styled as _, div};
use look::on_boards::Undecided;
use look::{BarKind, BarSize, ButtonKind, ControlSize, Lined as _, Signal, Size, Space, TabWidth, Type, Typeset as _};

use crate::title_timing::TitleTiming;

pub fn title_setting(timing: TitleTiming) -> Undecided {
    Undecided::new(move |window, cx| {
        let colors = look::colors(cx);
        let choices = timing.control(|_, _| {});
        let words = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(div().emphasis().child(TitleTiming::NAME))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_muted).child(timing.description()));
        h_flex()
            .w_full()
            .gap(Space::Large)
            .py(Space::Large)
            .line_under(cx)
            .typeset(Type::Body, window)
            .text_color(colors.text)
            .child(words)
            .child(div().flex_none().child(choices))
            .into_any_element()
    })
}

pub fn title_tabs(first: &'static str, second: Option<&'static str>) -> Undecided {
    Undecided::new(move |_, cx| {
        let tab = |id: &'static str, title: &'static str, showing| {
            look::tab(id, title, TabWidth::Even)
                .mark(look::chat_mark(Signal::Idle, Size::Inline, cx))
                .showing(showing)
                .closes(look::icon_button(
                    format!("close-{id}"),
                    ButtonKind::Borderless,
                    ControlSize::Small,
                    IconName::Close,
                ))
        };
        let tabs = h_flex()
            .h_full()
            .child(tab("first", first, second.is_none()))
            .children(second.map(|title| tab("second", title, true)));
        look::bar(BarKind::Tabs, BarSize::Regular)
            .child(tabs)
            .child(look::icon_button("new-tab", ButtonKind::Borderless, ControlSize::Regular, IconName::Plus))
            .into_any_element()
    })
}
