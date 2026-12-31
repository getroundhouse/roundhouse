//! Opened, the line says only that it's thinking, so the start isn't shown twice.

use gpui_kit::assets::IconName;
use gpui_kit::base::ScrollbarHandle as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, InteractiveElement as _, IntoElement, ParentElement, Styled, TestSupportExt as _, TextRun, Window,
    div, font,
};

use super::line::{self, CallLine, call_line};
use super::tools::Toggle;
use super::{Shared, written};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;

const TITLE: &str = "Thinking";
pub(super) const ICON: IconName = IconName::Brain;

pub(super) fn draw(thought: &str, toggle: &Toggle, window: &Window, cx: &App) -> AnyElement {
    let line = heading(toggle.key, thought, toggle.fold, toggle.open, toggle.shared, window, cx);
    let opened = || {
        Some(
            text(toggle.key, written(toggle, Text::Thinking, thought, None, crate::texts::Draws::default()), cx)
                .into_any_element(),
        )
    };
    line::drawn(line, None, opened, toggle, window, cx)
}

fn heading(
    key: &ItemKey,
    thought: &str,
    fold: Fold,
    open: bool,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> CallLine {
    let line = call_line(key.element("call"), ICON, TITLE);
    if open {
        return line;
    }
    let (text, truncated) = line::start(thought);
    if fold != Fold::Highlights {
        return line.summary(text);
    }
    let more = truncated || !fits(&text, shared, window, cx);
    line.opens(more)
        .when(!more, |line| line.accessibility_label(format!("{TITLE}, {text}")).copies(text.clone()))
        .highlight(text)
}

fn fits(text: &str, shared: &Shared, window: &Window, cx: &App) -> bool {
    let width = client_ui::chat_column::width(shared.list.viewport_bounds().size.width);
    let body = look::Type::Body;
    let measure = |words: &str| {
        let run = TextRun { len: words.len(), font: font(body.family(cx)), ..Default::default() };
        window.text_system().layout_line(words, body.size(window), &[run], None).width.ceil()
    };
    let lead = look::Size::Inline.width(window) + look::Space::Small.size() * 2.0;
    lead + measure(TITLE) + measure(text) <= width
}

pub(super) fn highlight(
    key: ItemKey,
    thought: &str,
    open: bool,
    shared: &Shared,
    window: &Window,
    cx: &App,
) -> CallLine {
    let this = shared.this.clone();
    heading(&key, thought, Fold::Highlights, open, shared, window, cx)
        .open(open)
        .placed_with(&shared.line_text)
        .on_toggle(move |cx| {
            let _ = this.update(cx, |t, cx| t.set_open_at_end(key.clone(), Fold::Highlights, !open, cx));
        })
}

/// Wherever it is, it's known by its [`find::view_id`].
pub(super) fn text(key: &ItemKey, text: impl IntoElement, cx: &App) -> impl IntoElement {
    div()
        .id(key.element("thinking"))
        .mb(look::Space::XSmall)
        .text_color(look::colors(cx).text_muted)
        .child(text)
        .test_support()
}
