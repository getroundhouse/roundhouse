//! A diagram still being written, whose fence isn't closed, is left to the kit as a code block, since it can't be drawn
//! till it's all there. A diagram is a leaf of its text holding its code, so a text has the same leaves either way, and
//! a selection copies its code.

use std::sync::Arc;

use gpui_kit::base::text::editor_host::{BlockNode, CodeBlock, FlowPosition};
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext};
use gpui_kit::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::Space;
use parking_lot::Mutex;

use super::super::LinkedImages;
use super::super::loading::Waiter;
use super::super::sources::Source;
use super::placement::Reading;
use crate::diagrams::{self, NotDrawn, Palette};
use crate::images_that_open;
use crate::rows::failed_line;

pub(super) const DIAGRAM: &str = "mermaid-diagram";
const NOT_DRAWN: &str = "Not drawn";
const NOT_DRAWN_LINE: &str = "diagram-not-drawn";

/// Where it starts in the text names the diagram's element, since no other block in the text shares it.
pub(crate) struct Diagram {
    text: Arc<str>,
    at: usize,
    leaf: Mutex<Option<u64>>,
}

impl Diagram {
    fn element(&self) -> ElementId {
        ElementId::Name(format!("diagram/{}", self.at).into())
    }
}

pub(crate) fn diagram_leaf(node: &MarkdownNode, key: u64) -> Option<String> {
    let diagram = node.data::<Diagram>()?;
    *diagram.leaf.lock() = Some(key);
    Some(diagram.text.to_string())
}

impl Reading {
    pub(super) fn diagram(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Code(code) = node else { return None };
        if !diagrams::is_diagram(code.lang.as_deref()) {
            return None;
        }
        let written = cx.node_source(node).filter(|written| closed(written))?;
        let at = self.from + cx.offset() + code.position.as_ref()?.start.offset;
        let diagram = Diagram { text: code.value.as_str().into(), at, leaf: Mutex::default() };
        Some(MarkdownNode::new(DIAGRAM, diagram).text(code.value.clone()).markdown(written.to_string()))
    }
}

/// Whether the fenced block `written` is closed, as `CommonMark` closes one. In a quote, each line after the first
/// starts with the quote's marks, which aren't the block's.
fn closed(written: &str) -> bool {
    let mut lines = written.lines();
    let Some(opening) = lines.next().map(|line| line.trim_start_matches(' ')) else { return false };
    let Some(fence) = opening.chars().next().filter(|fence| matches!(fence, '`' | '~')) else { return false };
    let long = opening.chars().take_while(|c| *c == fence).count();
    let closing = lines.last().map(|line| line.trim_start_matches(|c: char| c == '>' || c.is_whitespace()).trim_end());
    closing.is_some_and(|closing| closing.len() >= long && closing.chars().all(|c| c == fence))
}

impl<W: Waiter> LinkedImages<W> {
    /// Nothing while it's drawn, or its code block with why under it, if it can't be drawn.
    pub(super) fn diagram(&self, node: &MarkdownNode, waiter: W, window: &mut Window, cx: &mut App) -> AnyElement {
        let Some(diagram) = node.data::<Diagram>() else { return div().into_any_element() };
        let source = Source::Diagram(diagram.text.clone(), Palette::of(cx));
        match self.drawn(&source, waiter, cx) {
            Some(Ok(picture)) => images_that_open::whole(div().id(diagram.element()), picture),
            Some(Err(_)) => as_code(diagram, self.not_drawn(&source), window, cx),
            None => div().into_any_element(),
        }
    }
}

/// Why it isn't drawn goes under it, on the line a failed call has, so a mistake isn't taken for code the agent meant
/// to show.
fn as_code(diagram: &Diagram, why: Option<NotDrawn>, window: &mut Window, cx: &mut App) -> AnyElement {
    let mut code = CodeBlock::from_code(diagram.text.clone(), Some(diagrams::LANGUAGE));
    if let Some(leaf) = *diagram.leaf.lock() {
        code = code.with_leaf_key(leaf);
    }
    let block = BlockNode::CodeBlock(code);
    let at = FlowPosition::at(&[&block], 0, true);
    let drawn = block.render_with_id("code", at, &crate::texts::code_context(window, cx), window, cx);
    let said = why.map_or_else(String::new, |why| why.said());
    let label = if said.is_empty() { NOT_DRAWN.to_string() } else { format!("{NOT_DRAWN}: {said}") };
    let why = failed_line(NOT_DRAWN, &said, window, cx).id(NOT_DRAWN_LINE).role(Role::Label).aria_label(label);
    let why = why.mt(Space::XSmall).test_support();
    div().id(diagram.element()).child(drawn).child(why).test_support().into_any_element()
}
