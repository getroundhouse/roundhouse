#![cfg(test)]

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    Context, IntoElement, ParentElement as _, PlatformTextSystem, Render, Styled as _, Window, div, px, size,
};
use look::{Type, Typeset as _};

use super::capture::Picture;
use super::headless;

/// In `docs/spec/screens/`.
pub(crate) const NAME: &str = "tooltips";
pub(crate) const SPEC: &str = "components.md";
const NAME_WIDTH: f32 = 140.;
const ROW: f32 = 64.;
const MARGIN: f32 = 16.;

const TOOLTIPS: [(&str, &str, Option<&str>); 4] = [
    ("Words", "Hide sidebar", None),
    ("With its key", "Settings", Some("cmd-,")),
    ("Escape", "Cancel dictation", Some("escape")),
    (
        "Words that wrap",
        "Pairs this computer with the hub on the other machine, which can then open and work in its workspaces.",
        None,
    ),
];

struct Sheet;

impl Render for Sheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, pane, text) = {
            let colors = look::colors(cx);
            (colors.text_muted, colors.pane, colors.text)
        };
        let row = |&(what, words, key): &(&'static str, &'static str, Option<&'static str>),
                   window: &mut Window,
                   cx: &mut Context<Self>| {
            h_flex()
                .min_h(px(ROW))
                .items_center()
                .child(div().w(px(NAME_WIDTH)).typeset(Type::Detail).text_color(muted).child(what))
                // The kit leaves room round a tooltip for its shadow, which this takes back.
                .child(h_flex().ml(px(-12.)).child(look::shown_tooltip(words, key, window, cx)))
        };
        let rows: Vec<_> = TOOLTIPS.iter().map(|tooltip| row(tooltip, window, cx)).collect();
        v_flex().size_full().bg(pane).text_color(text).p(px(MARGIN)).children(rows)
    }
}

/// At the app's scale, as the screens are.
pub(crate) fn draw(text_system: &Arc<dyn PlatformTextSystem>) -> Picture {
    let mut cx = headless::app(text_system);
    #[expect(clippy::cast_precision_loss, reason = "a handful of rows")]
    let rows = TOOLTIPS.len() as f32;
    headless::draw(&mut cx, size(px(MARGIN * 2. + NAME_WIDTH + 360.), px(MARGIN * 2. + rows * ROW + 24.)), |_| Sheet)
}
