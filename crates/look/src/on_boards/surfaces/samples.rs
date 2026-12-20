use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{IntoElement, ParentElement as _, Styled as _, div};

use super::super::Undecided;
use crate::{Corner, EDGE, Shaped as _, Space, Type, Typeset as _, colors, hex};

pub fn surface_values() -> Undecided {
    Undecided::new(|window, cx| {
        let c = colors(cx);
        let s = crate::surfaces(cx);
        let role = |name: &'static str, color| {
            let swatch = div()
                .w(Space::XXLarge)
                .h(Space::XLarge)
                .corners(Corner::InlineControl)
                .border(EDGE)
                .border_color(c.edge)
                .bg(color);
            h_flex()
                .gap(Space::Small)
                .child(swatch)
                .child(div().child(name))
                .child(div().text_color(c.text_muted).child(hex(color)))
        };
        let group = |name: &'static str| v_flex().gap(Space::Small).child(div().emphasis().child(name));
        let ground = group("Surfaces")
            .child(role("pane", c.pane))
            .child(role("sidebar", c.sidebar))
            .child(role("inset", c.inset))
            .child(role("sidebar_status", c.sidebar_status))
            .child(role("over", c.over))
            .child(role("panel", s.panel))
            .child(role("raised", c.raised))
            .child(role("prompt", s.prompt));
        let edges = group("Edges and ink")
            .child(role("edge", c.edge))
            .child(role("panel_edge", s.panel_edge))
            .child(role("status_edge", s.status_edge))
            .child(role("sidebar_status_edge", s.sidebar_status_edge))
            .child(role("control_edge", c.control_edge))
            .child(role("field_focus", s.field_focus))
            .child(role("brand", c.brand))
            .child(role("on_light", s.on_light))
            .child(role("on_main", s.on_main))
            .child(role("main_edge", s.main_edge));
        let actions = group("Actions")
            .child(role("button", c.button))
            .child(role("checked", s.checked))
            .child(role("main", s.main))
            .child(role("main_hover", s.main_hover))
            .child(role("main_pressed", s.main_pressed));
        h_flex()
            .items_start()
            .gap(Space::XXLarge)
            .typeset(Type::Detail, window)
            .text_color(c.text)
            .child(ground)
            .child(edges)
            .child(actions)
            .into_any_element()
    })
}
