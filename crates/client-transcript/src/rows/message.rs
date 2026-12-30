use ::transcript::calls::shown_by_another_item;
use ::transcript::visible_call;
use client_core::transcript_log::Recorded;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div};
use look::Typeset as _;
use protocol::event::ContentBlock;

use super::around::{Around, BlockAround};
use super::tools::{self, Toggle};
use super::{Shared, empty, reply, row, thinking};
use crate::find::FindLook;

pub(super) fn draw(
    message: Recorded,
    around: &Around,
    shared: &Shared,
    find: &FindLook,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let mut rendered = Vec::new();
    let seq = message.first().order.id.seq;
    for ((item, block), drawing) in message.blocks().zip(&around.blocks) {
        if let ContentBlock::Call { call, .. } = block
            && shown_by_another_item(call, item.reply.as_deref())
        {
            continue;
        }
        let toggle = Toggle::of(drawing, seq, InRow::Own(drawing.position), shared, find);
        if let (Some((member, open)), ContentBlock::Call { call, .. }) = (&drawing.group, block) {
            if let Some(header) = member.header(call, drawing.server.clone(), *open, &toggle, window, cx) {
                rendered.push((header, true));
            }
            if !open {
                continue;
            }
            if let Some(line) = render_block(&toggle, block, drawing, window, cx) {
                rendered.push((member.child(line, window, cx).into_any_element(), member.is_last()));
            }
        } else if let Some(line) = render_block(&toggle, block, drawing, window, cx) {
            rendered.push((line, true));
        }
    }
    let Some(&(_, gap_after)) = rendered.last() else { return empty() };
    // Between calls in a group the bracket supplies the gap, even across log rows.
    let only_lines = message.blocks().all(|(_, block)| is_a_line(block));
    let mut message = row().gap_0().when(only_lines, |d| d.pb(look::Space::Small)).when(!gap_after, Styled::pb_0);
    let last = rendered.len() - 1;
    for (i, (line, gap)) in rendered.into_iter().enumerate() {
        message = message.child(line).when(gap && i != last, |d| d.child(div().h(look::Space::Small)));
    }
    message.into_any_element()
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
        ContentBlock::Text { text, images, skipped_images } => {
            reply(toggle, text, images, skipped_images, drawing.unheard_from)
        }
        ContentBlock::Thinking { text, .. } if text.is_empty() => return None,
        ContentBlock::Thinking { text, .. } => thinking::draw(text, toggle, window, cx),
        ContentBlock::Call { .. } => tools::call(toggle, visible_call(block)?, drawing, window, cx),
        ContentBlock::CallResult { .. } => tools::result(toggle, drawing.reply.result()?, window, cx),
        ContentBlock::Image { .. } => div()
            .typeset(look::Type::Detail, window)
            .text_color(look::colors(cx).text_muted)
            .child("Image")
            .into_any_element(),
        ContentBlock::Unknown => return None,
    })
}
