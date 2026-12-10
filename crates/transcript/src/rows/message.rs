use client_core::calls::Recorded;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};
use look::Typeset as _;
use protocol::event::ContentBlock;
use protocol::model::Seq;

use super::around::{Around, BlockAround};
use super::tools::{self, Toggle};
use super::{Shared, empty, reply, row, thinking};
use crate::find::FindLook;

pub(super) fn draw(
    seq: Seq,
    blocks: &[ContentBlock],
    around: &Around,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let rendered: Vec<AnyElement> = blocks
        .iter()
        .enumerate()
        .zip(&around.blocks)
        .filter_map(|((ix, block), drawing)| {
            let toggle = Toggle::of(drawing, seq, InRow::Own(ix), shared, find);
            render_block(&toggle, block, drawing, window, cx)
        })
        .collect();
    if rendered.is_empty() {
        return empty();
    }
    // Calls and thinking in a row read as one list, so they sit closer together than paragraphs do.
    let only_lines = blocks.iter().all(is_a_line);
    row().when(only_lines, |d| d.pb(look::Space::Small).gap(look::Space::Small)).children(rendered).into_any_element()
}

fn is_a_line(block: &ContentBlock) -> bool {
    matches!(block, ContentBlock::Call { .. } | ContentBlock::CallResult { .. } | ContentBlock::Thinking { .. })
}

/// Either way, `n` is the block its texts are placed in. The questions the agent asked are each drawn as a block, in
/// their order, so each one's texts are together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::rows) enum InRow {
    Own(usize),
    Nested(usize),
}

impl InRow {
    /// The same row, nested in the same block of its event, however deep.
    pub(in crate::rows) fn nesting(self) -> Self {
        match self {
            InRow::Own(block) | InRow::Nested(block) => InRow::Nested(block),
        }
    }
}

/// `toggle` is the one for `drawing`.
pub(super) fn render_block(
    toggle: &Toggle,
    block: &ContentBlock,
    drawing: &BlockAround,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    Some(match block {
        ContentBlock::Text { text, images } => reply(toggle, text, images, drawing.unheard_from),
        ContentBlock::Thinking { text } if text.is_empty() => return None,
        ContentBlock::Thinking { text } => thinking::draw(text, toggle, window, cx),
        ContentBlock::Call { .. } => {
            // One that asks the person something is drawn from its approval, and todo updates show in the steps tray.
            let recorded = Recorded::of(block).filter(|call| !call.asks_the_person() && !call.updates_todos())?;
            tools::call(toggle, recorded, drawing, window, cx)
        }
        ContentBlock::CallResult { .. } if drawing.with_call => return None,
        ContentBlock::CallResult { .. } => tools::result(toggle, drawing.reply.result()?, window, cx),
        ContentBlock::Image { .. } => div()
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child("Image")
            .into_any_element(),
        ContentBlock::Unknown => return None,
    })
}
