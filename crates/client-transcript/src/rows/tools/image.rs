//! What it was asked for is what came back with the image, as the model rewrote it, or else what the call asked, since
//! Codex says it only once the image is made.

use ::transcript::calls::{first_line, typed};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};
use look::Typeset as _;
use protocol::capability::calls::call::GenerateImage;

use super::line::call_line;
use super::{Answer, Toggle, block, line};
use crate::find::{self, Part as Text};

const TITLE: &str = "Make an image";

pub(super) fn draw(
    made: &GenerateImage,
    answer: Option<&Answer>,
    toggle: &Toggle,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let asked = typed::image_prompt(made, answer.map(Answer::output));
    let images = answer.map_or_default(Answer::images);
    let line = call_line(toggle.line_id(), IconName::ImagePlus, TITLE)
        .when_some(asked, |line, asked| line.summary(first_line(asked).to_string()))
        .copies(asked.unwrap_or(TITLE).to_string())
        .opens(asked.is_some() || !images.is_empty());
    let opened = || {
        if asked.is_none() && images.is_empty() {
            return None;
        }
        let said = asked.map(|asked| {
            let marked = find::marked(asked.to_string().into(), &toggle.marks(Text::Ask, asked), &[], None);
            div()
                .px(look::Space::Medium)
                .py(look::Space::Small)
                .typeset(look::Type::Body, window)
                .text_color(look::colors(cx).text_muted)
                .child(marked)
        });
        let shown = block::frame(cx)
            .children(said)
            .when(asked.is_some() && !images.is_empty(), |d| d.child(block::separator()))
            .when(!images.is_empty(), |d| d.child(block::images(images, window, cx)));
        Some(shown.into_any_element())
    };
    line::drawn(line, answer, opened, toggle, window, cx)
}
