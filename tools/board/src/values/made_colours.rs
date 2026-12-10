//! How the theme's colours are made, drawn from what `look` makes them from: every stop of the greys with the roles
//! that are it, and each role made to a contrast or as a wash, with the number it's made to.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Hsla, ParentElement as _, SharedString, Styled as _, Window, div, px};
use look::{Colors, Grey, NamedColor, Space, Type, Typeset as _};

/// Wide enough for the longest role's name on one line.
const STOP: f32 = 104.0;
const STOP_SWATCH: f32 = 40.0;
const LINE: f32 = 20.0;
const ROW: f32 = 28.0;
const SWATCH: f32 = 20.0;
const WAY: f32 = 320.0;

/// A way of making a colour to a number, with the roles made that way, from the least.
struct Way {
    title: &'static str,
    made: Vec<(NamedColor, f64, String)>,
}

fn ways(colors: &Colors) -> [Way; 3] {
    let roles = colors.roles();
    let way = |title, number: fn(&NamedColor) -> Option<f64>, written: fn(f64) -> String| {
        let mut made: Vec<_> =
            roles.iter().filter_map(|role| number(role).map(|number| (*role, number, written(number)))).collect();
        made.sort_by(|a, b| a.1.total_cmp(&b.1));
        Way { title, made }
    };
    [
        way("Text, by its contrast against the pane", NamedColor::text_contrast, |contrast| {
            format!("contrast {contrast}")
        }),
        way("Tints of copper, by their contrast against the pane", NamedColor::tint_contrast, |contrast| {
            format!("contrast {contrast}")
        }),
        way("Wash, by how much copper is over the pane", NamedColor::wash, |share| format!("{:.0}%", share * 100.0)),
    ]
}

fn swatch(color: Hsla, cx: &App) -> Div {
    div().flex_none().rounded(px(4.0)).border_1().border_color(look::colors(cx).edge).bg(color)
}

fn title(says: impl Into<SharedString>, window: &Window, cx: &App) -> Div {
    let muted = look::colors(cx).text_muted;
    div().h(px(ROW)).flex().items_end().pb_1().typeset(Type::Body, window).text_color(muted).child(says.into())
}

fn stop((at, grey): (usize, &Grey), window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let line = |says: String| div().h(px(LINE)).typeset(Type::Detail, window).child(says);
    v_flex()
        .w(px(STOP))
        .child(swatch(grey.color, cx).w(px(STOP - 8.0)).h(px(STOP_SWATCH)).mb_1())
        .child(line(at.to_string()).text_color(colors.text_muted))
        .child(line(grey.hex()).text_color(colors.text_faint))
        .children(grey.roles.iter().map(|role| line((*role).to_string())))
}

fn made_a_way(way: &Way, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let row = |(role, _, written): &(NamedColor, f64, String)| {
        h_flex()
            .h(px(ROW))
            .gap_2()
            .child(swatch(role.color, cx).size(px(SWATCH)))
            .child(div().w(px(110.0)).typeset(Type::Detail, window).child(role.name))
            .child(div().w(px(90.0)).typeset(Type::Detail, window).text_color(colors.text_muted).child(written.clone()))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_faint).child(role.hex()))
    };
    v_flex().w(px(WAY)).flex_none().child(title(way.title, window, cx)).children(way.made.iter().map(row))
}

pub(super) fn greys(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .items_start()
        .text_color(colors.text)
        .children(colors.greys().iter().enumerate().map(|grey| stop(grey, window, cx)))
}

pub(super) fn made(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .gap(Space::Large)
        .items_start()
        .text_color(colors.text)
        .children(ways(colors).iter().map(|way| made_a_way(way, window, cx)))
}
