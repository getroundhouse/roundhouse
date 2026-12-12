//! How the theme's colours are made, drawn from what `look` makes them from: every stop of the greys with the roles
//! that are it, and the roles made to a contrast or as a wash, each with the number it's made to.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, Hsla, ParentElement as _, Styled as _, Window, div, px};
use look::{Grey, NamedColor, Type, Typeset as _};

/// Wide enough for the longest role's name on one line.
const STOP: f32 = 104.0;
const STOP_SWATCH: f32 = 40.0;
const LINE: f32 = 20.0;
const ROW: f32 = 28.0;
const SWATCH: f32 = 20.0;
const WAY: f32 = 320.0;

/// Every role made to a number by `number`, from the least, with the number as `written` says it.
fn made(number: fn(&NamedColor) -> Option<f64>, written: fn(f64) -> String, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let mut made: Vec<_> =
        colors.roles().iter().filter_map(|role| number(role).map(|number| (*role, written(number), number))).collect();
    made.sort_by(|a, b| a.2.total_cmp(&b.2));
    let row = |(role, written, _): &(NamedColor, String, f64)| {
        h_flex()
            .h(px(ROW))
            .gap_2()
            .child(swatch(role.color, cx).size(px(SWATCH)))
            .child(div().w(px(110.0)).typeset(Type::Detail, window).child(role.name))
            .child(div().w(px(90.0)).typeset(Type::Detail, window).text_color(colors.text_muted).child(written.clone()))
            .child(div().typeset(Type::Detail, window).text_color(colors.text_faint).child(role.hex()))
    };
    v_flex().w(px(WAY)).flex_none().text_color(colors.text).children(made.iter().map(row))
}

fn contrast(contrast: f64) -> String {
    format!("contrast {contrast}")
}

pub(super) fn text(window: &Window, cx: &App) -> Div {
    made(NamedColor::text_contrast, contrast, window, cx)
}

pub(super) fn tints(window: &Window, cx: &App) -> Div {
    made(NamedColor::tint_contrast, contrast, window, cx)
}

pub(super) fn washes(window: &Window, cx: &App) -> Div {
    made(NamedColor::wash, |share| format!("{:.0}%", share * 100.0), window, cx)
}

fn swatch(color: Hsla, cx: &App) -> Div {
    div().flex_none().rounded(px(4.0)).border_1().border_color(look::colors(cx).edge).bg(color)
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

pub(super) fn greys(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    h_flex()
        .items_start()
        .text_color(colors.text)
        .children(colors.greys().iter().enumerate().map(|grey| stop(grey, window, cx)))
}
