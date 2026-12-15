//! Each block is drawn from its own parse, which reads it as the whole text's does where blocks are a blank line apart,
//! as a written document's are. What a block refers to elsewhere, a link's or a footnote's definition, it's parsed
//! with, after its own text, and doesn't draw.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::text::editor_host::{BlockNode, ColumnAlign, FlowPosition};

pub(crate) use super::markdown::TableCell;
use super::markdown::{keyed, keyed_table, read};
use super::taken::Taken;

pub(crate) struct TopBlock {
    /// Its bytes of the text, with the definitions it may refer to after them, so it reads as it would in the whole
    /// text.
    pub(crate) source: String,
    /// Bytes of `source` it draws. What's after them is only read.
    pub(crate) shown: usize,
    /// `None` for a text that's one block.
    pub(crate) flow: Option<FlowPosition>,
    /// Its leaves, in order.
    pub(crate) leaves: Arc<[super::Leaf]>,
    pub(crate) heading: bool,
    pub(crate) table: Option<TopTable>,
}

pub(crate) struct TopTable {
    /// Header first. A row the kit reads fewer cells in than the table has columns has only those.
    pub(crate) rows: Vec<Vec<TableCell>>,
    pub(crate) aligns: Vec<ColumnAlign>,
}

/// The blocks at the top of `source`, but for those that draw nothing, such as a link's definition. One the kit's
/// parser can't read, that doesn't say its blocks' places, or that may define a footnote other than at its top, is one
/// block, since the kit draws a footnote in a list or a quote as part of that.
pub(crate) fn top_blocks(source: &str) -> Vec<TopBlock> {
    cut(source, false)
}

/// An ordered list's item keeps its number, and items are as tight as the list's.
pub(crate) fn top_blocks_and_items(source: &str) -> Vec<TopBlock> {
    cut(source, true)
}

fn leaves_of(block: &BlockNode, from: usize) -> (Vec<super::Leaf>, Option<TopTable>) {
    let mut leaves = Vec::new();
    let BlockNode::Table(table) = block else {
        keyed(block.clone(), &mut leaves, None);
        return (leaves, None);
    };
    let rows = TableCell::of(table, keyed_table(table, &mut leaves, None).1, from);
    (leaves, Some(TopTable { rows, aligns: table.column_aligns().to_vec() }))
}

fn cut(source: &str, items: bool) -> Vec<TopBlock> {
    let whole = || {
        let leaves = super::leaves(source);
        vec![TopBlock {
            source: source.to_string(),
            shown: source.len(),
            flow: None,
            leaves,
            heading: false,
            table: None,
        }]
    };
    let Some(blocks) = read(source, 0, Taken::Standard, HashSet::new()) else { return whole() };
    let blocks: Vec<BlockNode> = blocks.into_iter().map(unaligned).collect();
    // A code block from its line's start, since a fence indented by a few spaces takes as many off each of its lines.
    // Anything else from its first word, since an indented line can be words in a block that it would be code at the
    // start of.
    let from_line = |start: usize| source[..start].trim_end_matches([' ', '\t']).len();
    let from_word = |start: usize| source.len() - source[start..].trim_start_matches([' ', '\t']).len();
    let starts = |block: &BlockNode, start: usize| {
        if matches!(block, BlockNode::CodeBlock(_)) { from_line(start) } else { from_word(start) }
    };
    let spans = blocks.iter().map(|block| block.span().map(|span| starts(block, span.start)..span.end));
    let Some(spans) = spans.collect::<Option<Vec<_>>>() else { return whole() };
    if blocks.iter().any(|block| nests_a_footnote(block, source)) {
        return whole();
    }
    let definitions = definitions(&blocks, &spans, source);
    let all: Vec<&BlockNode> = blocks.iter().collect();
    let last = all.iter().rposition(|block| draws(block)).unwrap_or(0);
    let block = |block: &BlockNode, span: Range<usize>, flow: FlowPosition| {
        let (leaves, table) = leaves_of(block, span.start);
        let own = &source[span];
        // Not after a code block, which refers to nothing, and one left open would take them in as code.
        let referred = if matches!(block, BlockNode::CodeBlock(_)) { "" } else { &referred_to(own, &definitions) };
        let heading = matches!(block, BlockNode::Heading { .. });
        TopBlock {
            source: format!("{own}{referred}"),
            shown: own.len(),
            flow: Some(flow),
            leaves: leaves.into(),
            heading,
            table,
        }
    };
    (blocks.iter().zip(spans).enumerate())
        .filter(|(_, (block, _))| draws(block))
        .flat_map(|(ix, (top, span))| {
            let flow = FlowPosition::at(&all, ix, ix == last);
            match listed(top).filter(|_| items) {
                Some(listed) => {
                    let count = listed.len();
                    let item = |(at, (item, span)): (usize, (&BlockNode, Range<usize>))| {
                        let flow = if at == 0 { flow } else { flow.first(true) };
                        let flow = if at + 1 == count { flow } else { flow.last(true) };
                        block(item, span, flow)
                    };
                    listed.into_iter().enumerate().map(item).collect()
                }
                None => vec![block(top, span, flow)],
            }
        })
        .collect()
}

/// The block itself, for one in an aligned HTML `<div>`, which the kit's parser wraps in a root that aligns it. Each
/// block is drawn from its own source, without the `<div>`, so it's read as it's drawn.
fn unaligned(block: BlockNode) -> BlockNode {
    if let BlockNode::Root { children, align: Some(_), .. } = &block
        && let [only] = children.as_slice()
    {
        return only.clone();
    }
    block
}

/// `None` unless every item says where it is.
fn listed(block: &BlockNode) -> Option<Vec<(&BlockNode, Range<usize>)>> {
    let BlockNode::List { children, .. } = block else { return None };
    children.iter().map(|item| Some((item, item.span().map(|span| span.start..span.end)?))).collect()
}

fn nests_a_footnote(block: &BlockNode, source: &str) -> bool {
    let defines = |child: &BlockNode| {
        let span = child.span();
        let own = span.and_then(|span| source.get(span.start..span.end)).map(|own| own.trim_start_matches([' ', '\t']));
        matches!(child, BlockNode::Paragraph(_)) && own.is_some_and(defines_a_footnote)
    };
    match block {
        BlockNode::Root { children, .. }
        | BlockNode::Blockquote { children, .. }
        | BlockNode::Surface { children, .. }
        | BlockNode::List { children, .. }
        | BlockNode::ListItem { children, .. } => {
            children.iter().any(|child| defines(child) || nests_a_footnote(child, source))
        }
        // These hold no blocks, nor does a kind a later kit adds, as far as this knows.
        BlockNode::Paragraph(_)
        | BlockNode::Heading { .. }
        | BlockNode::CodeBlock(_)
        | BlockNode::Custom { .. }
        | BlockNode::Table(_)
        | BlockNode::Break { .. }
        | BlockNode::HorizontalRule { .. }
        | BlockNode::Definition { .. }
        | BlockNode::Unknown
        | _ => false,
    }
}

/// The kit's parser makes one a paragraph that starts with its label.
fn defines_a_footnote(block: &str) -> bool {
    block.starts_with("[^") && block.find(']').is_some_and(|end| block[end + 1..].starts_with(':'))
}

fn draws(block: &BlockNode) -> bool {
    !matches!(block, BlockNode::Definition { .. })
}

struct Definition<'a> {
    written: &'a str,
    /// As [`matched`] has it, or `None` if it isn't clear, so it goes with whatever may refer to one.
    label: Option<String>,
}

fn definitions<'a>(blocks: &[BlockNode], spans: &[Range<usize>], source: &'a str) -> Vec<Definition<'a>> {
    let spans = (blocks.iter().zip(spans)).map(|(block, span)| (block, &source[span.clone()]));
    let defined = spans.filter(|(block, written)| !draws(block) || defines_a_footnote(written));
    let label = |written: &str| written.find(']').map(|end| matched(&written[1..end]));
    defined.map(|(_, written)| Definition { written, label: label(written) }).collect()
}

/// Only the definitions `own` may refer to, since a text such as a changelog can define hundreds. A label is looked for
/// anywhere, which is simpler than finding each reference, and one found that isn't a reference changes nothing it
/// shows.
fn referred_to(own: &str, definitions: &[Definition<'_>]) -> String {
    if !own.contains(']') {
        return String::new();
    }
    let own = matched(own);
    let referred =
        definitions.iter().filter(|definition| definition.label.as_ref().is_none_or(|label| own.contains(label)));
    referred.flat_map(|definition| ["\n\n", definition.written]).collect()
}

/// Folds `text` as Markdown does to match a reference to its definition. Markdown folds case by Unicode's rules, which
/// differ from lower case for a few letters, such as `ß`, whose references this misses.
fn matched(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::super::{Leaf, Taken, parse_shown};
    use super::top_blocks;

    #[test]
    fn a_text_is_cut_into_its_blocks_with_footnotes_defined_at_its_top() {
        let defined = |at: &str| format!("A note[^1].\n\nMore.\n\n{at}[^1]: The note.\n");
        let blocks = top_blocks(&defined(""));
        let drawn: Vec<_> =
            blocks.iter().map(|block| parse_shown(block.source.clone(), Taken::Standard, Some(block.shown))).collect();
        assert_eq!(
            drawn.iter().map(|parsed| parsed.leaves.iter().map(Leaf::shows).collect::<Vec<_>>()).collect::<Vec<_>>(),
            [["A note[1]."], ["More."], ["[1]: The note."]]
        );
        assert_eq!(top_blocks(&defined("> ")).len(), 1, "one in a quote is drawn whole");
        assert_eq!(top_blocks(&defined("- ")).len(), 1, "as is one in a list");
        let shown = "How to write one:\n\n```md\nA note[^1].\n\n[^1]: The note.\n```\n\nThat's all.\n";
        assert_eq!(top_blocks(shown).len(), 3, "but one in code is only words");
    }

    #[test]
    fn a_block_in_an_aligned_div_is_read_as_itself() {
        let source = "<div align=\"center\">\n\n# Title\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n</div>\n\nText.\n";
        let blocks = top_blocks(source);
        let read: Vec<_> =
            blocks.iter().map(|block| (&block.source[..block.shown], block.heading, block.table.is_some())).collect();
        assert_eq!(read[1], ("# Title", true, false), "a heading");
        assert_eq!(read[2], ("| a | b |\n|---|---|\n| 1 | 2 |", false, true), "a table");
    }

    #[test]
    fn a_block_is_parsed_with_only_the_definitions_it_refers_to() {
        let text = "See [the docs][Docs].\n\n[docs]: https://example.com/docs\n\n[other]: https://example.com/other\n";
        let sources: Vec<_> = top_blocks(text).into_iter().map(|block| block.source).collect();
        assert_eq!(sources, ["See [the docs][Docs].\n\n[docs]: https://example.com/docs"]);
    }
}
