use std::ops::Range;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListSizingBehavior,
    ListState, ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement, Styled, TestSupportExt as _,
    Window, div, list, px,
};
use look::{ChipKind, ChipSize, IconSizing as _, LineText, Type, Typeset as _};
use protocol::model::{CompactionLine, PromptLine};

use super::super::{Jumps, Kind, Line, PromptSender};
use crate::rows::{RESTARTED, RULE_ICON, compaction};

/// Room for two lines of most prompts: a card's regular width, as what opens over the chat is.
const WIDTH: Pixels = px(380.0);
const INSET: look::Space = look::ROWS_INSET;
/// About eight prompts of two lines.
const TALLEST: Pixels = px(420.0);
const GAP: look::Space = look::Space::XSmall;
const ROW_SIZE: look::RowSize = look::RowSize::Regular;
/// Up to four digits.
const NUMBER_WIDTH: Pixels = px(28.0);
/// How far past the list's edges rows are drawn, so one is ready before it scrolls in.
const OVERDRAW: Pixels = px(200.0);
/// How many rows above the prompt being read the list opens at, so it's seen among those before it.
const LEAD: usize = 2;

/// Set rather than left to the list, because the list measures a row before it knows how wide it is, which would count
/// a long prompt's lines unwrapped.
fn row_width() -> Pixels {
    WIDTH - (INSET.size() + look::EDGE) * 2.0
}

/// Kept for as long as the chat is, so each is measured once rather than each time the list opens.
pub(in super::super) struct Rows {
    pub(super) state: ListState,
    pub(super) lines: Rc<[Line]>,
}

impl Default for Rows {
    fn default() -> Self {
        Self { state: ListState::new(0, ListAlignment::Top, OVERDRAW).measure_all(), lines: Rc::from([]) }
    }
}

impl Rows {
    pub(in super::super) fn follow(&mut self, lines: &Rc<[Line]>) {
        let (changed, count) = changed(&self.lines, lines);
        if changed.is_empty() && count == 0 {
            return;
        }
        // A row put in is measured once it's in view, which is enough: the list is as tall as the rows in view.
        self.state.splice(changed, count);
        self.lines = lines.clone();
    }

    /// It goes by place rather than by how tall each row is, since none may have been measured yet.
    pub(in super::super) fn open_at(&self, being_read: usize) {
        self.state.scroll_to(ListOffset { item_ix: being_read.saturating_sub(LEAD), offset_in_item: px(0.0) });
    }
}

/// A prompt recorded joins the end, one the hub lists can come anywhere, and one whose text changed stays where it was.
pub(super) fn changed(was: &[Line], now: &[Line]) -> (Range<usize>, usize) {
    let start = was.iter().zip(now).take_while(|(was, now)| was == now).count();
    let end = was[start..].iter().rev().zip(now[start..].iter().rev()).take_while(|(was, now)| was == now).count();
    (start..was.len() - end, now.len() - start - end)
}

pub(in super::super) fn draw(
    lines: Rc<[Line]>,
    being_read: usize,
    rows: &Rows,
    jumps: Jumps,
    on_hover: impl Fn(&bool, &mut Window, &mut App) + 'static,
    line_text: LineText,
    cx: &App,
) -> AnyElement {
    let count = lines.len();
    let rows = list(rows.state.clone(), move |ix, window, cx| {
        div()
            .w(row_width())
            .when(ix + 1 < count, |d| d.pb(GAP))
            .child(match &lines[ix].kind {
                Kind::Prompt { line, number, sender } => {
                    row(lines[ix].row, line, *number, sender, ix == being_read, &jumps, &line_text, window, cx)
                }
                Kind::Compaction(compaction) => {
                    compaction_row(lines[ix].row, compaction, &jumps, &line_text, window, cx)
                }
                Kind::FreshContext(_) => {
                    told_row(&lines[ix], IconName::RotateCw, RESTARTED, &jumps, &line_text, window, cx)
                }
            })
            .into_any_element()
    })
    .with_sizing_behavior(ListSizingBehavior::Infer)
    .w(row_width())
    // The list measures as tall as all its rows, so it's the card that stops at the tallest, with the list shrinking
    // to fit inside it, rather than the card growing to the list's whole height.
    .flex_1()
    .min_h_0();
    look::over(cx)
        .flex()
        .flex_col()
        .id("outline-list")
        .role(Role::ListBox)
        .aria_label("Jump to a prompt or a compaction")
        .w(WIDTH)
        .max_h(TALLEST + (INSET.size() + look::EDGE) * 2.0)
        .p(INSET)
        // The wheel scrolls the list and not the chat under it.
        .occlude()
        .on_hover(on_hover)
        .child(rows)
        .test_support()
        .into_any_element()
}

#[expect(clippy::too_many_arguments, reason = "draws a prompt row from its line, sender, state and fonts")]
fn row(
    row: usize,
    prompt: &PromptLine,
    number: usize,
    sender: &PromptSender,
    being_read: bool,
    jumps: &Jumps,
    line_text: &LineText,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let words = label(prompt);
    let item = look::list_row(ElementId::Name(format!("outline-prompt/{row}").into()), ROW_SIZE)
        .wraps()
        .chosen(being_read)
        .on_click(jumps.to(prompt.seq()));
    match sender {
        PromptSender::Person => {
            let number =
                div().w(NUMBER_WIDTH).flex_none().text_right().text_color(colors.text_faint).child(number.to_string());
            let number = line_text.detail.set(number);
            let text = div()
                .flex_1()
                .min_w_0()
                .line_clamp(2)
                .text_ellipsis()
                .text_color(colors.text_muted)
                .child(words.clone());
            let text = line_text.body.set(text);
            item.listed(words).child(number).child(text).into_any_element()
        }
        PromptSender::Chat(chip) => {
            let chip_height = ChipSize::Small.height(window);
            let chip = match chip {
                Some(live) => live.inline().gives_way(),
                None => look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, "Another chat").gives_way(),
            };
            let from_name = chip.name();
            let accessible = format!("From {from_name}: {words}");
            let number = div()
                .w(NUMBER_WIDTH)
                .h(chip_height)
                .flex_none()
                .flex()
                .items_center()
                .justify_end()
                .typeset(Type::Detail, window)
                .text_color(colors.text_faint)
                .child(number.to_string());
            let from = div().flex_none().typeset(Type::Detail, window).text_color(colors.text_faint).child("From");
            let header =
                h_flex().h(chip_height).min_w_0().gap(look::Space::XSmall).items_center().child(from).child(chip);
            let text = div().min_w_0().line_clamp(2).text_ellipsis().text_color(colors.text_muted).child(words);
            let text = line_text.body.set(text);
            item.listed(accessible)
                .child(number)
                .child(v_flex().flex_1().min_w_0().gap(look::Space::XSmall).child(header).child(text))
                .into_any_element()
        }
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
