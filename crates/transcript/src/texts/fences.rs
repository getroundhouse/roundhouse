//! The Markdown parser also returns a code block for a fence that's still open. Leave that block to the kit, so it
//! grows as code until the closing marks arrive. Only a [`ClosedFence`] can reach a custom renderer.

use std::sync::{Arc, OnceLock};

use gpui_kit::base::text::editor_host::{BlockNode, CodeBlock, FlowPosition, RenderContext};
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{MarkdownExtensions, MarkdownNode, MarkdownParseContext};
use gpui_kit::{AnyElement, App, IntoElement as _, Window, div};

use super::code_blocks;

const FENCE: &str = "closed-fence";

#[derive(Clone, Copy)]
pub(super) enum Renderer {
    Mermaid,
}

/// Each language here needs a drawing in [`super::draws`]. The same name labels its code if drawing fails.
const LANGUAGES: &[(&str, Renderer)] = &[("mermaid", Renderer::Mermaid)];

pub(crate) struct ClosedFence {
    pub(super) renderer: Renderer,
    language: &'static str,
    text: Arc<str>,
    at: usize,
    leaf: OnceLock<u64>,
}

impl ClosedFence {
    fn read(node: &Node, cx: &MarkdownParseContext<'_>, from: usize) -> Option<MarkdownNode> {
        let Node::Code(code) = node else { return None };
        let tag = code.lang.as_deref()?;
        let &(language, renderer) = LANGUAGES.iter().find(|(name, _)| name.eq_ignore_ascii_case(tag))?;
        let position = code.position.as_ref()?;
        let written = cx.node_source(node)?;
        if !closed(written, &code.value) {
            return None;
        }
        let at = from + cx.offset() + position.start.offset;
        let text: Arc<str> = code.value.as_str().into();
        let fence = Self { renderer, language, text: text.clone(), at, leaf: OnceLock::new() };
        Some(MarkdownNode::new(FENCE, fence).text(text).markdown(written.to_string()))
    }

    pub(crate) fn text(&self) -> &Arc<str> {
        &self.text
    }

    /// Its byte in the whole text, even when only the end was parsed again.
    pub(crate) fn at(&self) -> usize {
        self.at
    }

    /// Find and copy see the same code before and after a fence closes. A renderer falling back to code uses that
    /// same leaf for selection.
    pub(super) fn leaf(node: &MarkdownNode, key: u64) -> Option<String> {
        let fence = node.data::<Self>()?;
        fence.leaf.get_or_init(|| key);
        Some(fence.text.to_string())
    }

    pub(crate) fn as_code(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let code = CodeBlock::from_code(self.text.clone(), Some(self.language));
        let block = BlockNode::CodeBlock(match self.leaf.get() {
            Some(&key) => code.with_leaf_key(key),
            None => code,
        });
        let at = FlowPosition::at(&[&block], 0, true);
        let context = code_blocks::with_actions(RenderContext::from_app(cx), window);
        block.render_with_id("code", at, &context, window, cx)
    }
}

/// Markdown keeps every literal run of backticks and tildes in the code and omits the closing fence. A list or
/// quote can change indentation and line endings, but never adds those marks. Only an ambiguous last line needs
/// a count, as when the code itself ends in a shorter fence.
fn closed(written: &str, body: &str) -> bool {
    let Some((_, after_opening)) = written.split_once(['\r', '\n']) else { return false };
    let end = after_opening.trim_end_matches([' ', '\t']);
    ["```", "~~~"].into_iter().any(|marks| {
        end.ends_with(marks)
            && (!body.ends_with(marks) || after_opening.matches(marks).count() > body.matches(marks).count())
    })
}

pub(super) fn reading(extensions: MarkdownExtensions, from: usize) -> MarkdownExtensions {
    extensions.block_parser(move |node: &Node, cx: &MarkdownParseContext<'_>| ClosedFence::read(node, cx, from))
}

pub(super) fn drawing(
    draw: impl Fn(&ClosedFence, &mut Window, &mut App) -> AnyElement + Send + Sync + 'static,
) -> MarkdownExtensions {
    MarkdownExtensions::default().block_renderer(
        FENCE,
        move |node: &MarkdownNode, window: &mut Window, cx: &mut App| {
            let Some(fence) = node.data::<ClosedFence>() else { return div().into_any_element() };
            draw(fence, window, cx)
        },
    )
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::text::editor_host::BlockNode;

    use super::{ClosedFence, Renderer};
    use crate::texts::parse::{Taken, again, gone_on, parse};

    const REPLY: Taken = Taken::Agent { file_chips: true };

    #[test]
    fn only_a_closed_block_with_a_renderer_is_taken() {
        let first = "```mermaid\nflowchart LR\n  A --> B\n```";
        let second = "~~~~Mermaid\ngraph TD\n  C --> D\n~~~~~";
        let text = format!("Before.\n\n{first}\n\n{second}\n\n```rust\nlet x = 1;\n```\n\n```\nuntagged\n```");
        for taken in [Taken::Document, REPLY] {
            let parsed = parse(text.clone(), taken);
            let blocks = parsed.blocks.as_slice();
            let [
                BlockNode::Paragraph(_),
                BlockNode::Custom { node: a, .. },
                BlockNode::Custom { node: b, .. },
                BlockNode::CodeBlock(_),
                BlockNode::CodeBlock(_),
            ] = blocks
            else {
                panic!("{blocks:?}");
            };
            assert_eq!((a.as_text(), a.as_markdown()), ("flowchart LR\n  A --> B", first));
            assert_eq!((b.as_text(), b.as_markdown()), ("graph TD\n  C --> D", second));
            for node in [a, b] {
                let fence = node.data::<ClosedFence>().unwrap();
                assert!(matches!(fence.renderer, Renderer::Mermaid));
                assert_eq!(fence.language, "mermaid");
            }
        }
    }

    #[test]
    fn fence_marks_still_in_the_code_do_not_close_a_block() {
        for end in ["", "    ```", "> ```", "\t```", "```\u{a0}", "~~~", "``` more", "``", "    ```\n"] {
            let source = format!("```mermaid\ngraph TD\n{end}");
            let parsed = parse(source.clone(), REPLY);
            assert!(matches!(parsed.blocks.as_slice(), [BlockNode::CodeBlock(_)]), "{source:?}");
        }
    }

    #[test]
    fn a_closing_line_is_separate_from_the_code_even_in_an_empty_block_or_after_literal_marks() {
        for source in [
            "```mermaid\n```",
            "```mermaid\n\n```",
            "```mermaid\n\n\n```",
            "```mermaid\n    ```\n```",
            "```mermaid\n> ```\n  ```\t ",
            "```mermaid\r\ngraph TD\r\n A --> B\r\n```",
            "~~~mermaid\rgraph TD\r A --> B\r~~~",
        ] {
            let parsed = parse(source.to_owned(), REPLY);
            assert!(matches!(parsed.blocks.as_slice(), [BlockNode::Custom { .. }]), "{source:?}");
        }
    }

    #[test]
    fn the_parser_decides_which_marks_belong_to_the_list_and_quote() {
        for (end, closed) in [("```", false), ("    ````", false), ("  ````", true)] {
            let source = format!("> - ````mermaid\n>   graph TD\n>   {end}\n");
            let parsed = parse(source.clone(), REPLY);
            let [BlockNode::Blockquote { children, .. }] = parsed.blocks.as_slice() else { panic!("{source:?}") };
            let [BlockNode::List { children, .. }] = children.as_slice() else { panic!("{source:?}") };
            let [BlockNode::ListItem { children, .. }] = children.as_slice() else { panic!("{source:?}") };
            assert_eq!(matches!(children.as_slice(), [BlockNode::Custom { .. }]), closed, "{source:?}");
            assert_eq!(matches!(children.as_slice(), [BlockNode::CodeBlock(_)]), !closed, "{source:?}");
        }
    }

    #[test]
    fn quote_marks_can_separate_a_carriage_return_and_a_line_feed_in_the_source() {
        let open = "> ```mermaid\r> graph TD\r> \n>     ```";
        for (source, closed) in [(open.to_owned(), false), (format!("{open}\n> ```"), true)] {
            let parsed = parse(source, REPLY);
            let [BlockNode::Blockquote { children, .. }] = parsed.blocks.as_slice() else { panic!("a quote") };
            assert_eq!(matches!(children.as_slice(), [BlockNode::Custom { .. }]), closed);
        }
    }

    #[test]
    fn the_last_mark_alone_completes_the_fence_and_keeps_its_place_in_the_text() {
        let before = "First café.\n\n";
        let open = format!("{before}```mermaid\ngraph TD\n``");
        let closed = format!("{open}`");
        let was = parse(open, REPLY);
        assert!(matches!(was.blocks.last(), Some(BlockNode::CodeBlock(_))));
        let at = again(&was, &closed).expect("only the end needs parsing");
        assert_eq!(at.byte, before.len());

        let now = gone_on(&was, at, closed.clone());

        let Some(BlockNode::Custom { node, .. }) = now.blocks.last() else { panic!("missing fence") };
        let fence = node.data::<ClosedFence>().unwrap();
        assert_eq!(fence.at(), before.len());
        assert_eq!(fence.leaf.get(), Some(&1));
        assert_eq!(now.leaves[1].said(), "graph TD");
        assert_eq!(now.leaves, parse(closed.clone(), Taken::Standard).leaves);

        let more = format!("{closed}\n\nAfter\n\n```mermaid\ngraph LR");
        let after = gone_on(&now, again(&now, &more).unwrap(), more);
        assert!(matches!(after.blocks[1], BlockNode::Custom { .. }));
        assert_eq!(after.leaves[2].said(), "After");
        assert!(matches!(after.blocks.last(), Some(BlockNode::CodeBlock(_))));
    }
}
