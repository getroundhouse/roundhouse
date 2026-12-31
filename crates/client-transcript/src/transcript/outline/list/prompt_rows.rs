use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, Pixels, Role, SharedString,
    StatefulInteractiveElement, Styled, TestSupportExt as _, Window, div, px,
};
use look::{ChipKind, ChipSize, IconSizing as _, LineText, Space};
use protocol::model::{CompactionLine, PromptLine};

use super::super::{Jumps, Kind, Line, PromptSender};
use crate::rows::{self, REBUILT, RULE_ICON, compaction};

const NUMBER_WIDTH: Pixels = px(28.0);
const ROW_SIZE: look::RowSize = look::RowSize::Regular;

pub(super) struct Rows {
    pub jumps: Jumps,
    pub text: LineText,
    pub width: Pixels,
}

impl Rows {
    pub(super) fn row(&self, item: &Line, active: bool, window: &Window, cx: &App) -> AnyElement {
        let Kind::Prompt { line, number, sender } = &item.kind else {
            let row = match &item.kind {
                Kind::Compaction(c) => compaction_row(item.row, c, &self.jumps, &self.text, window, cx),
                Kind::FreshContext(_) => {
                    told_row(item, IconName::RotateCw, REBUILT, &self.jumps, &self.text, window, cx)
                }
                Kind::Prompt { .. } => unreachable!(),
            };
            return div().w(self.width).child(row).into_any_element();
        };
        let colors = look::colors(cx);
        let ink = if active { colors.current } else { colors.text_faint };
        let number = self.text.detail.set(div().flex_none().text_color(ink).child(number.to_string()));
        let mut words = label(line);
        let body = self.text.body.set(
            div()
                .min_w_0()
                .line_clamp(3)
                .text_ellipsis()
                .text_color(if active { colors.text } else { colors.text_muted })
                .child(words.clone()),
        );
        let mut bubble =
            rows::bubble(cx).max_w(self.width).border(look::EDGE).border_color(gpui_kit::transparent_black());
        if let PromptSender::Chat(chip) = sender {
            let chip = chip.as_ref().map_or_else(
                || look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, "Another chat"),
                client_ui::LiveChip::inline,
            );
            words = format!("From {}: {words}", chip.name()).into();
            bubble = rows::outlined(bubble, cx).child(rows::sent_by(chip, window, cx));
        }
        let bubble = bubble.when(active, |d| d.border_color(colors.brand)).child(body);
        h_flex()
            .id(ElementId::Name(format!("outline-prompt/{}", item.row).into()))
            .role(Role::ListBoxOption)
            .aria_selected(active)
            .aria_label(words)
            .cursor_pointer()
            .gap(Space::Small)
            .child(number)
            .child(bubble)
            .on_click(self.jumps.to(line.seq()))
            .test_support()
            .into_any_element()
    }
}

/// Faint and on one line, so it reads as a mark between the prompts rather than one of them.
fn compaction_row(
    row: usize,
    compaction: &CompactionLine,
    jumps: &Jumps,
    line_text: &LineText,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let said = |to, between| -> SharedString {
        let freed = compaction::freed(compaction.before_tokens, compaction.after_tokens, to);
        let who = compaction::who(compaction.by);
        freed.map_or_else(|| who.into(), |freed| format!("{who}{between}{freed}").into())
    };
    // In words, since a screen reader would read the arrow out as one.
    let (label, said) = (said("to", ", "), said("→", " · "));
    // The compaction's icon, as its rule in the chat has it.
    let icon = Icon::new(crate::rows::compaction::ICON).sized(RULE_ICON, window).text_color(colors.text_faint);
    let icon = div().w(NUMBER_WIDTH).flex_none().flex().justify_end().items_center().child(icon);
    let text = div().flex_1().min_w_0().truncate().text_color(colors.text_faint).child(said);
    let text = line_text.detail.set(text);
    look::list_row(ElementId::Name(format!("outline-compaction/{row}").into()), ROW_SIZE)
        .listed(label)
        .on_click(jumps.to(compaction.seq))
        .child(icon)
        .child(text)
        .into_any_element()
}

/// Faint and on one line, as a compaction is.
fn told_row(
    line: &Line,
    icon: IconName,
    said: &str,
    jumps: &Jumps,
    line_text: &LineText,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let row = line.row;
    let said = SharedString::from(said.to_string());
    let icon = Icon::new(icon).sized(RULE_ICON, window).text_color(colors.text_faint);
    let icon = div().w(NUMBER_WIDTH).flex_none().flex().justify_end().items_center().child(icon);
    let text = div().flex_1().min_w_0().truncate().text_color(colors.text_faint).child(said.clone());
    let text = line_text.detail.set(text);
    look::list_row(ElementId::Name(format!("outline-told/{row}").into()), ROW_SIZE)
        .listed(said)
        .on_click(jumps.to(line.seq()))
        .child(icon)
        .child(text)
        .into_any_element()
}

/// What a prompt's line in the outline says: its text, or for one that only carries files, how many.
pub(super) fn label(line: &PromptLine) -> SharedString {
    if line.text().is_empty() {
        ::transcript::calls::count(usize::try_from(line.files()).unwrap_or(usize::MAX), "file", "files").into()
    } else {
        line.text().to_string().into()
    }
}
