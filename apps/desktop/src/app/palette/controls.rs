use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::Icon;
use gpui_kit::{App, Div, HighlightStyle, Styled as _, StyledText, Window, div};
use look::{IconSize, IconSizing as _, KeyKind, Type, Typeset as _};

pub(super) fn key(binding: impl Into<gpui_kit::SharedString>) -> look::Key {
    look::key(KeyKind::Capped, binding)
}

pub(super) fn icon(name: Lucide, window: &Window, cx: &App) -> Icon {
    Icon::new(name).sized(IconSize::Regular, window).text_color(look::colors(cx).text_muted)
}

pub(super) fn detail(window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted)
}

pub(super) fn matched(words: &str, query: &str, cx: &App) -> StyledText {
    let Ok(needle) = protocol::find::Needle::new(query) else {
        return StyledText::new(words.to_owned());
    };
    highlighted(words, needle.ranges(words), cx)
}

pub(super) fn highlighted(words: &str, ranges: impl Iterator<Item = std::ops::Range<usize>>, cx: &App) -> StyledText {
    let colors = look::colors(cx);
    let style =
        HighlightStyle { background_color: Some(colors.found()), color: Some(colors.text), ..Default::default() };
    StyledText::new(words.to_owned()).with_highlights(ranges.map(|range| (range, style)))
}
