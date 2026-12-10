use client_core::calls::Other;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, Div, IntoElement, ParentElement, SharedString, Window};
use serde_json::Value;

use super::line::{Line, Part};
use super::{Answer, Outcome, Toggle, block, line};
use crate::find::Part as Text;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) fn draw(
    other: &Other,
    server: Option<&SharedString>,
    input: &Value,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let icon = if server.is_some() { IconName::Plug } else { IconName::Wrench };
    let detail = other.detail.clone().filter(|_| !toggle.open);
    let line = Line::new(icon, other.title.clone())
        .part(
            server
                .cloned()
                .map(|server| Part::Chip(look::chip(look::ChipKind::Server, look::ChipSize::Regular, server))),
        )
        .part(other.tool.clone().map(|tool| Part::Note(tool.into())))
        .part(detail.map(|detail| Part::Code(detail.into())))
        .shows_output(true);
    // With no description, the title is the tool's name, made readable by the app.
    let line = if other.tool.is_some() { line.found(toggle) } else { line };
    let opened = || Some(opened(input, answer, toggle, window, cx).into_any_element());
    line::drawn(line, answer, opened, toggle, window, cx)
}

pub(super) fn shown(other: &Other, input: &Value, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    if other.tool.is_some() {
        gather.plain(key, Text::Title, &other.title);
    }
    shown_opened(input, answer, key, gather);
}

/// What [`opened`] shows.
pub(super) fn shown_opened(input: &Value, answer: Option<&Answer>, key: &ItemKey, gather: &mut Gather) {
    gather.inside(key, Fold::Output, |gather| {
        gather.plain(key, Text::Input, block::code_text(&json(input)));
        if let Some(text) = came_back(answer).and_then(Answer::text_beside_images) {
            gather.plain(key, Text::Output, &block::output_text(text));
        }
    });
}

/// What the call sent back, unless the person denied it, in which case nothing came back and the call's line says so.
fn came_back(answer: Option<&Answer>) -> Option<&Answer> {
    answer.filter(|answer| !matches!(answer.outcome(), Outcome::Denied(_)))
}

fn json(input: &Value) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}

/// The call's input, then what came back.
pub(super) fn opened(input: &Value, answer: Option<&Answer>, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    block::frame(cx)
        .child(block::label("Input", window, cx))
        .child(block::code(toggle, Text::Input, "json", "", &json(input), window, cx))
        .when_some(came_back(answer), |d, answer| {
            let color = if answer.failure().is_some() { colors.error } else { colors.text };
            let images = answer.images();
            d.child(block::separator())
                .child(block::label("Output", window, cx))
                .when_some(answer.text_beside_images(), |d, text| {
                    d.child(block::output(toggle, Text::Output, text, color, window, cx))
                })
                .when(!images.is_empty(), |d| d.child(block::images(images, window, cx)))
        })
}
