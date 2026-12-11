//! A block of a Markdown file that was removed or added, as a document draws its diff rendered: tinted, with a quote's
//! rule at its start.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ElementId, Hsla, IntoElement, ParentElement as _, Pixels, RenderOnce, ScrollHandle, SharedString,
    Styled, Window, div, px,
};

use super::tables::Mark;
use crate::selection::{Scrolled, Selection};
use crate::texts::{Draws, Of, TextAt, Texts, Written, top_blocks_and_items};

/// The first block of `source`, which is Markdown, as it was before it was removed.
pub fn removed_block(id: impl Into<ElementId>, source: impl Into<SharedString>) -> ChangedBlock {
    ChangedBlock::of_source(Mark::Removed, id.into(), source.into())
}

/// The first block of `source`, which is Markdown, as it is now it's been added.
pub fn added_block(id: impl Into<ElementId>, source: impl Into<SharedString>) -> ChangedBlock {
    ChangedBlock::of_source(Mark::Added, id.into(), source.into())
}

#[derive(IntoElement)]
#[must_use]
pub struct ChangedBlock {
    mark: Mark,
    text: Text,
    kept_next: bool,
}

enum Text {
    /// Drawn alone, as a board draws it, with nothing to select it with.
    Alone { id: ElementId, source: SharedString },
    /// Drawn by the document it's part of, which selects and finds in it.
    Drawn(AnyElement),
}

/// Its corner at its end, and the room above and below it.
#[derive(Clone, Copy)]
pub(crate) struct BlockShape {
    pub(crate) corner: Pixels,
    pub(crate) around: Pixels,
}

impl BlockShape {
    pub(crate) const BUILT: BlockShape = BlockShape { corner: px(4.0), around: px(2.0) };
}

impl ChangedBlock {
    fn of_source(mark: Mark, id: ElementId, source: SharedString) -> Self {
        ChangedBlock { mark, text: Text::Alone { id, source }, kept_next: false }
    }

    /// `text` as the document drew it, with a paragraph's gap below if `kept_next`, a block that didn't change, is
    /// after it.
    pub(super) fn of_drawn(mark: Mark, text: AnyElement, kept_next: bool) -> Self {
        ChangedBlock { mark, text: Text::Drawn(text), kept_next }
    }

    /// Drawn in `shape`, which in the app is [`BlockShape::BUILT`]. It's given rather than read here, so that
    /// `on_boards` can draw an option that isn't decided in another.
    pub(crate) fn drawn(self, shape: BlockShape, cx: &mut App) -> AnyElement {
        let text = match self.text {
            Text::Drawn(text) => text,
            Text::Alone { id, source } => alone(id, &source, cx),
        };
        let colors = look::colors(cx);
        let block = div()
            .w_full()
            .my(shape.around)
            .pl(look::Space::Medium)
            .pr(look::Space::Small)
            .py(look::Space::XSmall)
            .border_l(look::QUOTE_RULE)
            .border_color(color(self.mark, colors))
            .rounded_r(shape.corner)
            .when(self.kept_next, |block| block.mb(look::Space::Medium));
        tinted(block, self.mark, colors).child(text).into_any_element()
    }
}

impl RenderOnce for ChangedBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.drawn(BlockShape::BUILT, cx)
    }
}

/// `source`'s first block, drawn as a document draws one that changed, in a frame with a separate selection. A block
/// this short is parsed as it's drawn, so it's whole in the first frame.
fn alone(id: ElementId, source: &str, cx: &mut App) -> AnyElement {
    let Some(block) = top_blocks_and_items(source).into_iter().next() else { return div().into_any_element() };
    let texts = Texts::new(|_, _| {});
    let selection = Selection::new(texts.clone(), cx.focus_handle());
    // One marked has no gap above or below it, which would be tinted, and its marks keep it apart.
    let flow = block.flow.map(|flow| flow.first(true).last(true));
    let written = Written::unfound(TextAt::first_of(Of::Document(0)), id.clone(), &block.source)
        .block_of_a_text(flow, block.shown);
    let text = texts.drawing(Of::Document(0), || texts.draw(&selection, &written, Draws::default()));
    Scrolled::new((id, "frames"), ScrollHandle::new(), &selection, text).into_any_element()
}

pub(super) fn tinted<E: Styled>(element: E, mark: Mark, colors: &look::Colors) -> E {
    let element = element.bg(look::Strength::Soft.of(color(mark, colors)));
    if mark == Mark::Removed { element.text_color(colors.text_muted).line_through() } else { element }
}

pub(super) fn color(mark: Mark, colors: &look::Colors) -> Hsla {
    match mark {
        Mark::Removed => colors.removed,
        Mark::Added => colors.added,
    }
}
