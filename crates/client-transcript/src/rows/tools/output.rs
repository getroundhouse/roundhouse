use ::transcript::output::{Control, Output};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, Hsla, ParentElement, Styled, Window, div};
use look::{ButtonKind, ControlSize, Lined as _, Side, Space, Type, Typeset as _};

use super::{Toggle, block};
use crate::find::Part;
use crate::folds::Fold;

pub(super) fn standalone(output: &Output, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    block::frame(cx).when(matches!(output.control, Control::Format), |d| d.child(heading(output, toggle, window, cx)))
}

pub(super) fn heading(output: &Output, toggle: &Toggle, window: &Window, cx: &App) -> Div {
    if !matches!(output.control, Control::Format) {
        return block::label("Output", window, cx);
    }
    let action = if output.open { "Show original" } else { "Show formatted" };
    h_flex()
        .px(Space::Medium)
        .pt(Space::XSmall)
        .justify_between()
        .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_faint).child("Output"))
        .child(button(output, toggle, action).stands_out(&[Side::Right]))
}

pub(super) fn draw(output: &Output, frame: Div, toggle: &Toggle, color: Hsla, window: &Window, cx: &App) -> Div {
    let texts = output
        .body
        .iter()
        .map(|piece| block::styled_output(toggle, piece.part, piece.text, piece.json, color, window, cx));
    let frame = frame.children(texts);
    let Control::Data(data) = output.control else { return frame };
    let icon = if output.open { IconName::ChevronDown } else { IconName::ChevronRight };
    let button = button(output, toggle, "Structured data").icon(icon).stands_out(&[Side::Left]);
    let nested = v_flex().ml(Space::Medium).mb(Space::Small).child(h_flex().child(button)).when(output.open, |d| {
        let body = block::styled_output(toggle, Part::Structured, data, true, color, window, cx);
        d.child(div().ml(Space::Small).line_left(cx).child(body))
    });
    frame.child(nested)
}

fn button(output: &Output, toggle: &Toggle, label: &'static str) -> look::Button {
    let (this, key, seq, open) = (toggle.shared.this.clone(), toggle.key.clone(), toggle.seq, output.open);
    look::button(key.element("toggle-structured"), ButtonKind::Quiet, ControlSize::Small, label).on_click(
        move |_, _, cx| {
            let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Structured, !open, cx));
        },
    )
}
