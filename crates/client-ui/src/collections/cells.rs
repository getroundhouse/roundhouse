use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div};
use look::{Corner, EDGE, IconSize, IconSizing as _, RowSize, Shaped as _, Space, Type, Typeset as _};

pub(crate) fn frame(cx: &App) -> Div {
    let colors = look::colors(cx);
    v_flex().corners(Corner::Card).bg(colors.inset).border(EDGE).border_color(colors.edge)
}

pub(super) fn content() -> Div {
    h_flex().flex_1().min_w_0().px(Space::XSmall).gap(Space::Small)
}

pub(super) fn detail(text: &str, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.to_owned())
}

pub(super) fn glyph(icon: IconName, window: &Window, cx: &App) -> Icon {
    Icon::new(icon).sized(IconSize::Large, window).text_color(look::colors(cx).text_muted)
}

pub fn preferences(name: &str, note: &str, window: &Window, cx: &App) -> look::ListRow {
    let text = v_flex()
        .min_w_0()
        .child(div().emphasis().truncate().child(name.to_owned()))
        .child(detail(note, window, cx).truncate());
    let label = format!("{name}, {note}");
    look::list_row("preferences", RowSize::Regular)
        .listed(label.clone())
        .tooltip(label)
        .wraps()
        .child(content().gap(Space::Medium).child(glyph(IconName::Settings2, window, cx)).child(text))
}

// Keep the distinguishing word visible when names share a long prefix.
pub(super) fn title(name: &str, keep_ending: bool) -> Div {
    let line = h_flex().flex_1().min_w_0().gap(Space::XSmall);
    if keep_ending
        && let Some((start, end)) = name.rsplit_once(' ').filter(|(_, s)| !s.is_empty() && s.chars().count() <= 14)
    {
        line.child(div().min_w_0().truncate().child(start.to_owned()))
            .child(div().min_w_0().truncate().flex_none().max_w_full().child(end.to_owned()))
    } else {
        line.child(div().min_w_0().truncate().child(name.to_owned()))
    }
}

pub(super) fn measure(s: &str, kind: Type, window: &Window, cx: &App) -> Pixels {
    let run = gpui_kit::TextRun { len: s.len(), font: gpui_kit::font(kind.family(cx)), ..Default::default() };
    window.text_system().layout_line(s, kind.size(window), &[run], None).width.ceil()
}

pub(super) fn warning(expired: bool, window: &Window, cx: &App) -> Icon {
    let colors = look::colors(cx);
    let ink = if expired { colors.error } else { colors.warning };
    Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, window).text_color(ink)
}
