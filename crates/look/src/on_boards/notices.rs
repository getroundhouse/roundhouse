//! Feedback that fits in the control where the person can act.

use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{AppContext as _, IntoElement as _, ParentElement as _, Styled as _, div, px};

use super::Undecided;
use crate::{
    ChipSize, ControlSize, Corner, EDGE, FieldKind, IconSize, IconSizing as _, Shaped as _, Space, Strength, Type,
    Typeset as _, colors,
};

pub fn name_taken(value: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        let status = div().flex_none().typeset(Type::Detail, window).text_color(colors(cx).error).child("Name taken");
        crate::field("name", &input, FieldKind::Boxed, ControlSize::Regular).after(status).into_any_element()
    })
}

pub fn skipped_file(name: &'static str, reason: &'static str) -> Undecided {
    Undecided::new(move |window, cx| {
        let c = colors(cx);
        let edge = Strength::Strong.of(c.error);
        let size = IconSize::Regular;
        let close = Icon::new(IconName::Close).sized(size, window).text_color(c.text_muted);
        let status = h_flex()
            .typeset(Type::Detail, window)
            .text_color(c.text_muted)
            .gap(Space::XSmall)
            .child(div().text_color(c.error).child("Skipped"))
            .child("·")
            .child(reason);
        h_flex()
            .h(ChipSize::Regular.height(window))
            .gap(px(6.0))
            .pl(Space::Small)
            .pr(px(6.0))
            .corners(Corner::Control)
            .border(EDGE)
            .border_color(edge)
            .bg(Strength::XXSoft.of(c.error))
            .child(div().typeset(Type::Body, window).text_color(c.text).child(name))
            .child(div().w(EDGE).h(size.size(window)).bg(edge))
            .child(status)
            .child(close)
            .into_any_element()
    })
}
