use client_ui::references::{ReferenceChip, References, Waiter};
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ParentElement as _, Window, div};
use look::Typeset as _;

use super::reading::{Named, REFERENCE};

/// A chip among a paragraph's words is a small one, shorter than their line.
const SIZE: look::ChipSize = look::ChipSize::Small;

pub(crate) fn drawing<W: Waiter>(
    extensions: MarkdownExtensions,
    references: &References<W>,
    drawer: W,
) -> MarkdownExtensions {
    extensions.plugin(DrawsReferences { references: references.clone(), drawer })
}

struct DrawsReferences<W> {
    references: References<W>,
    drawer: W,
}

impl<W: Waiter> MarkdownPlugin for DrawsReferences<W> {
    fn name(&self) -> &str {
        REFERENCE
    }

    fn parse(&self, _: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        None
    }

    /// Draws a mention as a chip where it can. Otherwise the kit draws the link as it was written.
    fn render_inline(
        &self,
        node: &MarkdownNode,
        _: &InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let named = node.data::<Named>()?;
        let said = self.references.read(&named.ask, self.drawer, cx)?;
        let label = self.references.label(&named.ask);
        // The first mention, which is the one a text titles, is known by only its label, and a later one by where it
        // is, too, so none share an element. It opens nothing itself: a click opens the link it's the words of, as the
        // kit opens any link, to where the link goes, such as a comment.
        let name = if named.first { label.clone() } else { format!("{label}/{}", named.at) };
        let chip = ReferenceChip::of(name, SIZE, label, said, self.references.clone())?
            .when(named.first, ReferenceChip::titled);
        // It's drawn as the link, among the words around it, whose underline, and any bold, italics or line through
        // them, the chip, its card and its menu would take.
        let chip = div().apart_from_its_text().child(chip);
        Some(InlineElement::new(chip).with_baseline(SIZE.baseline(window, cx)))
    }
}
