//! The outline board's reference sample showing prompts you sent alongside prompts from another chat, compactions, and
//! fresh-context retries.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, ElementId, IntoElement, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::on_boards::Undecided;
use look::{ChipKind, ChipSize, IconSizing as _, LineText, RowSize, Space, Type, Typeset as _};
use protocol::event::CompactedBy;

use crate::rows::{RESTARTED, RULE_ICON, compaction};

const POPOVER_WIDTH: Pixels = px(380.0);
const NUMBER_WIDTH: Pixels = px(28.0);
const TICK_WIDTH: Pixels = px(12.0);
const TICK_HEIGHT: Pixels = px(3.0);
const OUTLINED_TICK_HEIGHT: Pixels = px(4.0);
const TICK_PITCH: Pixels = px(12.0);
const DOT: Pixels = px(4.0);
const STRIP_GAP: Pixels = px(24.0);

fn row_width() -> Pixels {
    POPOVER_WIDTH - (look::ROWS_INSET.size() + look::EDGE) * 2.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineReading {
    Yours,
    FromChat,
}

enum Entry {
    Yours(&'static str),
    FromChat { chat: &'static str, text: &'static str },
    Compaction { before: u64, after: u64 },
    FreshContext,
}

fn entries() -> &'static [Entry] {
    &[
        Entry::Yours("Move the JSON parser to the new error type."),
        Entry::FromChat {
            chat: "Review errors",
            text: "Keep the public error names unchanged so the CLI doesn’t break. I’ll update the callers once your PR is open.",
        },
        Entry::Compaction { before: 180_000, after: 14_000 },
        Entry::FromChat { chat: "Review errors", text: "One more thing: include the byte offset in parse errors." },
        Entry::Yours("Should line and column be computed lazily or stored on the error?"),
        Entry::FreshContext,
    ]
}

pub fn outline_sample(reading: OutlineReading) -> Undecided {
    Undecided::new(move |window, cx| {
        let active = match reading {
            OutlineReading::Yours => 4,
            OutlineReading::FromChat => 1,
        };
        let line_text = LineText::new(window, cx);
        let list = popover(active, &line_text, window, cx);
        let strip = tick_strip(active, cx);
        h_flex().items_start().gap(STRIP_GAP).child(list).child(strip).into_any_element()
    })
}

fn tick_strip(active: usize, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let ticks = entries().iter().enumerate().map(|(ix, entry)| {
        let color = if ix == active { colors.text } else { colors.text_faint };
        let mark = match entry {
            Entry::Yours(_) => div().w_full().h(TICK_HEIGHT).bg(color),
            Entry::FromChat { .. } => div().w_full().h(OUTLINED_TICK_HEIGHT).border(look::EDGE).border_color(color),
            Entry::Compaction { .. } | Entry::FreshContext => div().size(DOT).bg(color),
        };
        div().h(TICK_PITCH).w_full().flex().items_center().justify_center().child(mark.rounded_full())
    });
    v_flex().w(TICK_WIDTH).pt(px(4.0)).children(ticks).into_any_element()
}

fn popover(active: usize, line_text: &LineText, window: &Window, cx: &App) -> AnyElement {
    let mut number = 0usize;
    let rows = entries().iter().enumerate().map(|(ix, entry)| {
        let chosen = ix == active;
        if matches!(entry, Entry::Yours(_) | Entry::FromChat { .. }) {
            number += 1;
        }
        let body = match entry {
            Entry::Yours(text) => prompt_row(ix, number, text, chosen, line_text, cx),
            Entry::FromChat { chat, text } => from_chat_row(ix, number, chat, text, chosen, line_text, window, cx),
            Entry::Compaction { before, after } => compaction_row(ix, *before, *after, line_text, window, cx),
            Entry::FreshContext => told_row(ix, IconName::RotateCw, RESTARTED, line_text, window, cx),
        };
        div().w(row_width()).when(ix + 1 < entries().len(), |d| d.pb(Space::XSmall)).child(body)
    });
    look::over(cx).flex().flex_col().w(POPOVER_WIDTH).p(look::ROWS_INSET).children(rows).into_any_element()
}

fn prompt_row(
    ix: usize,
    number: usize,
    text: &'static str,
    chosen: bool,
    line_text: &LineText,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let number = div().w(NUMBER_WIDTH).flex_none().text_right().text_color(colors.text_faint).child(number.to_string());
    let number = line_text.detail.set(number);
    let words = div().flex_1().min_w_0().line_clamp(2).text_ellipsis().text_color(colors.text_muted).child(text);
    let words = line_text.body.set(words);
    look::list_row(ElementId::Name(format!("outline-board-row-{ix}").into()), RowSize::Regular)
        .wraps()
        .chosen(chosen)
        .child(number)
        .child(words)
        .into_any_element()
}

#[expect(clippy::too_many_arguments, reason = "board sample helper matching the outline row layout")]
fn from_chat_row(
    ix: usize,
    number: usize,
    chat: &'static str,
    text: &'static str,
    chosen: bool,
    line_text: &LineText,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let colors = look::colors(cx);
    let chip_height = ChipSize::Small.height(window);
    let chip = look::chip(ChipKind::WorkspaceOrChat, ChipSize::Small, chat).gives_way();
    let from = div().flex_none().typeset(Type::Detail, window).text_color(colors.text_faint).child("From");
    let header = h_flex().h(chip_height).min_w_0().gap(Space::XSmall).items_center().child(from).child(chip);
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
    let words = div().min_w_0().line_clamp(2).text_ellipsis().text_color(colors.text_muted).child(text);
    let words = line_text.body.set(words);
    look::list_row(ElementId::Name(format!("outline-board-row-{ix}").into()), RowSize::Regular)
        .wraps()
        .chosen(chosen)
        .child(number)
        .child(v_flex().flex_1().min_w_0().gap(Space::XSmall).child(header).child(words))
        .into_any_element()
}

fn compaction_row(ix: usize, before: u64, after: u64, line_text: &LineText, window: &Window, cx: &App) -> AnyElement {
    let freed = compaction::freed(Some(before), Some(after), "→");
    let who = compaction::who(CompactedBy::Agent);
    let said = freed.map_or_else(|| who.to_string(), |freed| format!("{who} · {freed}"));
    told_row(ix, compaction::ICON, &said, line_text, window, cx)
}

fn told_row(ix: usize, icon: IconName, said: &str, line_text: &LineText, window: &Window, cx: &App) -> AnyElement {
    let colors = look::colors(cx);
    let mark = Icon::new(icon).sized(RULE_ICON, window).text_color(colors.text_faint);
    let icon = div().w(NUMBER_WIDTH).flex_none().flex().justify_end().items_center().child(mark);
    let text = div().flex_1().min_w_0().truncate().text_color(colors.text_faint).child(said.to_string());
    let text = line_text.detail.set(text);
    look::list_row(ElementId::Name(format!("outline-board-row-{ix}").into()), RowSize::Regular)
        .child(icon)
        .child(text)
        .into_any_element()
}
