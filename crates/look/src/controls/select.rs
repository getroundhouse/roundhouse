use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, TestSupportExt as _,
    Window, div,
};

use crate::{
    ControlSize, Corner, EDGE, Hand as _, IconSize, IconSizing as _, Shaped as _, Space, Type, Typeset as _, colors,
};

pub fn select(
    id: impl Into<SharedString>,
    icon: Lucide,
    chosen: impl Into<SharedString>,
    build: impl Fn(crate::Menu, &mut Window, &mut App) -> crate::Menu + 'static,
    window: &Window,
    cx: &App,
) -> gpui_kit::AnyElement {
    let (id, chosen) = (id.into(), chosen.into());

    let colors = colors(cx);
    let opens = Icon::new(IconName::ChevronsUpDown).sized(IconSize::Regular, window).text_color(colors.text_faint);
    let drawn = h_flex()
        .id(id)
        .test_support()
        .hand()
        .w_full()
        .h(ControlSize::Large.height(window))
        // The icon is under a well's checkboxes, and the words under its rows' names.
        .px(Space::Medium)
        .gap(Space::Small)
        .corners(Corner::Control)
        .border(EDGE)
        .border_color(colors.control_edge)
        .bg(colors.inset)
        .child(Icon::new(icon).sized(IconSize::Large, window).text_color(colors.text_muted))
        .child(div().flex_1().min_w_0().truncate().typeset(Type::Body, window).child(chosen))
        .child(opens);
    crate::menus::Trigger::Field.menu(drawn, colors.raised_hover, build, window).into_any_element()
}
