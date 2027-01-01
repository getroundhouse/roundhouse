use client_ui::references::{ReferenceChip, References, Waiter};
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, ElementId, InteractiveElement as _, ParentElement as _, TestSupportExt as _, Window, div};
use look::{RightClickMenu as _, Tooltipped as _, Typeset as _};

use super::reading::{Local, Named, REFERENCE};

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
        let baseline = SIZE.baseline(window, cx);
        let inline = |id: String, chip: look::Chip| {
            div().id(ElementId::Name(id.into())).test_support().apart_from_its_text().child(chip)
        };
        if let Some(local) = node.data::<Local>() {
            let words = node.as_text().to_string();
            let Some(link) = &local.link else {
                // Older messages can have links to things that no longer have a destination.
                return Some(InlineElement::new(div().apart_from_its_text().child(words)));
            };
            let id = ElementId::Name(format!("roundhouse/{}/{}", link, local.at).into());
            let chip = self.references.inline(link, &words, id, self.drawer, cx)?;
            let (references, leads_to) = (self.references.clone(), link.clone());
            let chip = inline(format!("chip/{link}/{}", local.at), chip)
                .right_click_menu(move |menu, window, _| references.link_rows(menu, &leads_to, window), window);
            return Some(InlineElement::new(chip).with_baseline(baseline));
        }
        let named = node.data::<Named>()?;
        let said = self.references.read(&named.ask, self.drawer, cx)?;
        let label = self.references.label(&named.ask);
        // The first mention, which is the one a text titles, is known by only its label, and a later one by where it
        // is, too, so none share an element. It opens nothing itself: a click opens the link it's the words of, as the
        // kit opens any link, to where the link goes, such as a comment.
        let name = if named.first { label.clone() } else { format!("{label}/{}", named.at) };
        if said == protocol::model::ReferenceSaid::Missing {
            // The hub couldn't read it, but the person's browser may have access through the original link.
            let chip = look::unresolved_chip(SIZE, node.as_text().to_string());
            let chip = inline(format!("reference/{name}"), chip)
                .says("Roundhouse can’t see this issue or pull request on GitHub", window);
            return Some(InlineElement::new(chip).with_baseline(baseline));
        }
        let chip = ReferenceChip::of(name, SIZE, label, said, self.references.clone())?
            .when(named.first, ReferenceChip::titled);
        // It's drawn as the link, among the words around it, whose underline, and any bold, italics or line through
        // them, the chip, its card and its menu would take.
        let chip = div().apart_from_its_text().child(chip);
        Some(InlineElement::new(chip).with_baseline(baseline))
    }
}
