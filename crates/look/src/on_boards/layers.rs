//! A contained fill takes its colour from the surface around it. The same popup crosses several backgrounds.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{Div, Hsla, IntoElement, ParentElement as _, Styled as _, Window, div, px};

use super::Undecided;
use crate::{Colors, Space, Strength, Type, Typeset as _, colors, hex, over, surfaces};

type Layer = (&'static str, Hsla);

pub fn surface_layers() -> Undecided {
    Undecided::new(|window, cx| {
        let c = colors(cx);
        let s = surfaces(cx);
        let field = Strength::Strong.of(c.control_edge);
        let inside = |layers| nested(layers, c, window);
        let contained = h_flex()
            .gap(Space::Large)
            .child(inside([("1 · Dialog", c.dialog), ("List", c.inset), ("Search", c.inset)]))
            .child(inside([("2 · Page", c.pane), ("Form", c.pane), ("Token field", field)]))
            .child(inside([("3 · Sidebar", c.sidebar), ("Update", c.sidebar_status), ("Main action", s.main)]));
        let popup = |name, fill| {
            let sample = over(cx).p(Space::Large).child(label("Popup", c.over, c, window));
            v_flex()
                .w(px(304.0))
                .bg(fill)
                .p(Space::Large)
                .pb(Space::XXLarge)
                .gap(Space::Large)
                .child(label(name, fill, c, window))
                .child(sample)
        };
        let floating = h_flex()
            .gap(Space::Large)
            .child(popup("4 · Sidebar", c.sidebar))
            .child(popup("5 · Hover card", c.over))
            .child(popup("6 · Update", c.sidebar_status));
        let row = |title, samples| v_flex().gap(Space::Medium).child(div().emphasis().child(title)).child(samples);
        v_flex()
            .gap(Space::XLarge)
            .text_color(c.text)
            .typeset(Type::Body, window)
            .child(row("Contained  ·  Compare each fill with its immediate surroundings", contained))
            .child(row("Floating  ·  The same popup over the sidebar, a hover card and an update", floating))
            .into_any_element()
    })
}

fn nested(layers: [Layer; 3], c: &Colors, window: &Window) -> Div {
    let nested = layers.into_iter().rev().fold(None, |inside: Option<Div>, (name, fill)| {
        let row = label(name, fill, c, window);
        Some(v_flex().bg(fill).p(Space::Large).gap(Space::Large).child(row).children(inside))
    });
    v_flex().w(px(304.0)).children(nested)
}

fn label(name: &'static str, fill: Hsla, c: &Colors, window: &Window) -> Div {
    let paint = if fill.a < 1.0 { format!("{:.0}% control edge", fill.a * 100.0) } else { hex(fill) };
    let value = div().typeset(Type::Detail, window).text_color(c.text_muted).child(paint);
    h_flex().justify_between().child(name).child(value)
}
