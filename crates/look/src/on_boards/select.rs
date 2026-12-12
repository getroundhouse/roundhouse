//! A choice of one from a few, set into a dialog.

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, IconName, h_flex};
use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, TestSupportExt as _, div,
};

use super::Undecided;
use crate::{ControlSize, Corner, EDGE, IconSize, IconSizing as _, Shaped as _, Space, Type, Typeset as _, colors};

/// A choice of one from a few, shown as a field shows what's typed: its icon and its words, and at its end the mark
/// that it opens the rest. It's drawn closed, and opens a menu once it's built.
pub fn select(id: impl Into<SharedString>, icon: Lucide, chosen: impl Into<SharedString>) -> Undecided {
    let (id, chosen) = (id.into(), chosen.into());
    Undecided::new(move |window, cx| {
        let colors = colors(cx);
        let opens = Icon::new(IconName::ChevronsUpDown).sized(IconSize::Regular, window).text_color(colors.text_faint);
        h_flex()
            .id(id)
            .test_support()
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
            .child(opens)
            .into_any_element()
    })
}
