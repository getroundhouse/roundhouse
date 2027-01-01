use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

pub(crate) use ::transcript::markdown::ATOM;
use ::transcript::markdown::unless_it_panics;
use gpui_kit::SharedString;
use gpui_kit::base::text::editor_host::{BlockNode, InlineNode, LinkMark, Paragraph, Table, parse_markdown};

use super::super::ClosedFence;
use super::leaf::{Atom, Leaf};
use super::taken::Taken;
use crate::references;

pub(crate) struct Parsed {
    pub(in super::super) source: String,
    pub(in super::super) blocks: Vec<BlockNode>,
    /// By key, which is its place in the text. A selection's bytes, and find's matches, are in what each shows.
    pub(crate) leaves: Arc<[Leaf]>,
    /// The kit's parser leaves these in the blocks for its text view to find, so a text drawn from its blocks is given
    /// them itself.
    pub(in super::super) links: BTreeMap<SharedString, LinkMark>,
    /// `None` when it's to be parsed whole, as one that may define a link is, or one with a block the kit's parser
    /// didn't say the place of.
    pub(super) starts: Option<Vec<Start>>,
    /// Whether it was parsed whole, rather than joined from what it was parsed as before and what it went on to, which
    /// can differ, as [`again`] says.
    pub(in super::super) whole: bool,
    pub(in super::super) taken: Taken,
}

impl Parsed {
    /// Where the link `under` finds leads, by the words of `leaf` each link is.
    pub(in super::super) fn link(&self, leaf: u64, under: impl Fn(&Range<usize>) -> bool) -> Option<SharedString> {
        let leaf = self.leaves.get(usize::try_from(leaf).ok()?)?;
        let (_, link) = leaf.links.iter().find(|(words, _)| under(words))?;
        // One written as a reference leads where its definition says, as the kit draws it.
        let defined = link.identifier.as_ref().and_then(|identifier| self.links.get(identifier));
        Some(defined.unwrap_or(link).url.clone())
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Start {
    pub(super) byte: usize,
    pub(super) leaf: usize,
}

/// One the kit's parser can't read is a paragraph, as it's written.
pub(in super::super) fn parse(source: String, taken: Taken) -> Parsed {
    parse_shown(source, taken, None)
}

/// What's after `shown` is only read, for the definitions a reference or a footnote's mark in it is read by.
pub(in super::super) fn parse_shown(source: String, taken: Taken, shown: Option<usize>) -> Parsed {
    let (mut blocks, mut leaves, mut starts, mut links) = (Vec::new(), Vec::new(), Some(Vec::new()), BTreeMap::new());
    if let Some(mut read) = read(&source, 0, taken, HashSet::new()) {
        // Before what isn't its own goes, since its references go where the definitions after it say.
        defined(&read, &mut links);
        if let Some(shown) = shown {
            read.retain(|block| block.span().is_none_or(|span| span.start < shown));
        }
        more(read, 0, taken, &mut blocks, &mut leaves, &mut starts);
    } else {
        let mut paragraph = Paragraph::default();
        paragraph.push(InlineNode::new(&source[..shown.unwrap_or(source.len())]));
        blocks.push(BlockNode::Paragraph(leaf(paragraph, &mut leaves, None)));
        starts = None;
    }
    if may_define(&source) {
        starts = None;
    }
    made(source, blocks, leaves, starts, true, taken, links)
}

#[derive(Clone, Copy, Debug)]
pub(in super::super) struct Again {
    pub(in super::super) byte: usize,
    pub(super) block: usize,
    pub(super) leaf: usize,
}

/// Where to go on parsing `source` from: the line its last block starts on that has a blank line before it, and no list
/// just before, so a block the new text continues isn't split in two, as the kit's text view parses a text it's given
/// more of. From the line's start, not the block's, since a fence indented by a few spaces takes as many off each of
/// its lines.
///
/// The kit's parser reads a few things by what's far before them, such as a table after a quote's lazy line, so this
/// can differ from a whole parse, as it can in the kit's text view.
pub(in super::super) fn again(parsed: &Parsed, source: &str) -> Option<Again> {
    let starts = parsed.starts.as_ref()?;
    if source.len() <= parsed.source.len() || !source.starts_with(&parsed.source) {
        return None;
    }
    let after_list = |block: usize| block > 0 && matches!(parsed.blocks[block - 1], BlockNode::List { .. });
    let block = (0..starts.len()).rev().find(|&block| apart(source, starts[block].byte) && !after_list(block))?;
    let Start { byte, leaf } = starts[block];
    let byte = source[..byte].trim_end_matches([' ', '\t']).len();
    (!may_define(&source[byte..])).then_some(Again { byte, block, leaf })
}

pub(in super::super) fn gone_on(parsed: &Parsed, again: Again, source: String) -> Parsed {
    let seen = seen_before(parsed, again);
    match rest(&source, again, parsed.taken, seen) {
        Some(rest) => joined(parsed, again, source, rest),
        None => parse(source, parsed.taken),
    }
}

pub(in super::super) fn seen_before(parsed: &Parsed, again: Again) -> HashSet<references::Seen> {
    if matches!(parsed.taken, Taken::Agent { .. }) && references::may_link(&parsed.source[..again.byte]) {
        references::seen_in(&parsed.blocks[..again.block])
    } else {
        HashSet::new()
    }
}

pub(in super::super) fn rest(
    source: &str,
    again: Again,
    taken: Taken,
    seen: HashSet<references::Seen>,
) -> Option<Vec<BlockNode>> {
    read(source, again.byte, taken, seen)
}

pub(in super::super) fn joined(parsed: &Parsed, again: Again, source: String, rest: Vec<BlockNode>) -> Parsed {
    let Again { byte, block, leaf } = again;
    let (mut blocks, mut leaves) = (parsed.blocks[..block].to_vec(), parsed.leaves[..leaf].to_vec());
    let mut starts = parsed.starts.as_ref().map(|starts| starts[..block].to_vec());
    more(rest, byte, parsed.taken, &mut blocks, &mut leaves, &mut starts);
    // Parsed again from its start, it's parsed whole.
    let mut links = BTreeMap::new();
    defined(&blocks, &mut links);
    made(source, blocks, leaves, starts, byte == 0, parsed.taken, links)
}

/// A blank line before it, or nothing, means no block before it ended because it started.
fn apart(source: &str, byte: usize) -> bool {
    fn blank_end(text: &str) -> &str {
        text.trim_end_matches([' ', '\t', '\r'])
    }
    let before = blank_end(&source[..byte]);
    before.strip_suffix('\n').map_or(before.is_empty(), |above| {
        let above = blank_end(above);
        above.is_empty() || above.ends_with('\n')
    })
}

/// A text with one is parsed whole, since a definition decides how a reference to it is read, before it as well as
/// after. Code such as TypeScript's `[key: string]: T` looks like one too, which costs only a whole parse.
fn may_define(text: &str) -> bool {
    let marker = |c: char| c.is_whitespace() || c.is_ascii_digit() || matches!(c, '>' | '-' | '*' | '+' | '.' | ')');
    text.contains("]:") && text.lines().any(|line| line.trim_start_matches(marker).starts_with('['))
}

fn more(
    parsed: Vec<BlockNode>,
    from: usize,
    taken: Taken,
    blocks: &mut Vec<BlockNode>,
    leaves: &mut Vec<Leaf>,
    starts: &mut Option<Vec<Start>>,
) {
    for block in parsed {
        let start = block.span().map(|span| Start { byte: from + span.start, leaf: leaves.len() });
        match (starts.as_mut(), start) {
            (Some(starts), Some(start)) => starts.push(start),
            (Some(_), None) => *starts = None,
            (None, _) => {}
        }
        blocks.push(keyed(block, leaves, (taken == Taken::Prompt).then_some(from)));
    }
}

fn made(
    source: String,
    blocks: Vec<BlockNode>,
    leaves: Vec<Leaf>,
    starts: Option<Vec<Start>>,
    whole: bool,
    taken: Taken,
    links: BTreeMap<SharedString, LinkMark>,
) -> Parsed {
    Parsed { source, blocks, leaves: leaves.into(), links, starts, whole, taken }
}

/// Parses `text` from `from` into the kit's blocks, on any thread.
pub(in super::super) fn read(
    text: &str,
    from: usize,
    taken: Taken,
    seen: HashSet<references::Seen>,
) -> Option<Vec<BlockNode>> {
    let source = &text[from..];
    unless_it_panics(|| parse_markdown(source, taken.read_with(source, from, seen)))
}

/// As the Markdown standard has it, the first definition of one is the one it goes by, wherever it is, even inside a
/// quote or a list.
fn defined(blocks: &[BlockNode], links: &mut BTreeMap<SharedString, LinkMark>) {
    for block in blocks {
        match block {
            BlockNode::Definition { identifier, url, title, .. } => {
                let link = || LinkMark { url: url.clone(), identifier: Some(identifier.clone()), title: title.clone() };
                links.entry(identifier.clone()).or_insert_with(link);
            }
            BlockNode::Root { children, .. }
            | BlockNode::Blockquote { children, .. }
            | BlockNode::List { children, .. }
            | BlockNode::ListItem { children, .. } => defined(children, links),
            // These hold no blocks, nor does a kind a later kit adds, as far as this knows.
            BlockNode::Paragraph(_)
            | BlockNode::Heading { .. }
            | BlockNode::CodeBlock(_)
            | BlockNode::Custom { .. }
            | BlockNode::Table(_)
            | BlockNode::Break { .. }
            | BlockNode::HorizontalRule { .. }
            | BlockNode::Unknown
            | _ => {}
        }
    }
}

pub(crate) fn leaves(source: &str) -> Arc<[Leaf]> {
    parse(source.to_owned(), Taken::Standard).leaves
}

pub(super) fn keyed(block: BlockNode, leaves: &mut Vec<Leaf>, prompt: Option<usize>) -> BlockNode {
    let all = |children: Vec<BlockNode>, leaves: &mut Vec<Leaf>| -> Vec<BlockNode> {
        children.into_iter().map(|child| keyed(child, leaves, prompt)).collect()
    };
    match block {
        BlockNode::Root { children, align, indent, span } => {
            BlockNode::Root { children: all(children, leaves), align, indent, span }
        }
        BlockNode::Paragraph(paragraph) => BlockNode::Paragraph(leaf(paragraph, leaves, prompt)),
        BlockNode::Heading { level, children, span } => {
            BlockNode::Heading { level, children: leaf(children, leaves, prompt), span }
        }
        BlockNode::Blockquote { children, span } => BlockNode::Blockquote { children: all(children, leaves), span },
        BlockNode::List { children, ordered, start, span } => {
            BlockNode::List { children: all(children, leaves), ordered, start, span }
        }
        BlockNode::ListItem { children, spread, checked, task_marker, span } => {
            BlockNode::ListItem { children: all(children, leaves), spread, checked, task_marker, span }
        }
        BlockNode::CodeBlock(code) => {
            let key = next_key(leaves);
            leaves.push(Leaf::text(code.code().to_string()));
            BlockNode::CodeBlock(code.with_leaf_key(key))
        }
        BlockNode::Table(table) => BlockNode::Table(keyed_table(&table, leaves, prompt).0),
        BlockNode::Custom { node, state } => {
            if let Some(code) = ClosedFence::leaf(&node, next_key(leaves)) {
                leaves.push(Leaf::text(code));
            }
            BlockNode::Custom { node, state }
        }
        // These have no text to select, nor does a kind a later kit adds, since the kit's are
        // non-exhaustive, so they're drawn as they are.
        BlockNode::Break { .. }
        | BlockNode::HorizontalRule { .. }
        | BlockNode::Definition { .. }
        | BlockNode::Unknown
        | _ => block,
    }
}

/// Adds `paragraph`'s text to `leaves` and keys the paragraph to it, unless it's only images. The kit draws a keyed
/// paragraph with an image in it as a flow of text, which doesn't grow when an image comes in after it's first laid
/// out, and one that's only images as images, which do.
fn leaf(paragraph: Paragraph, leaves: &mut Vec<Leaf>, prompt: Option<usize>) -> Paragraph {
    let paragraph = match prompt {
        Some(from) if paragraph.children().iter().any(|node| node.text().contains("://")) => {
            references::prompt_links(paragraph, from)
        }
        _ => paragraph,
    };
    let children = paragraph.children();
    if !children.is_empty() && children.iter().all(|node| node.as_image().is_some()) {
        return paragraph;
    }
    let atom = |node: &InlineNode| node.as_image().is_some() || node.as_custom().is_some();
    let (mut shows, mut atoms, mut links) = (String::new(), Vec::new(), Vec::new());
    for (ix, node) in children.iter().enumerate() {
        if atom(node) {
            shows.push(ATOM);
            atoms.push(if references::named(node) || crate::file_links::is_chip(node) {
                let label = node.as_custom().and_then(|chip| {
                    chip.data::<references::Named>()
                        .and_then(|data| data.label.clone())
                        .or_else(|| chip.data::<references::Local>().and_then(|data| data.label.clone()))
                        .or_else(|| chip.data::<crate::file_links::FileChip>().and_then(|data| data.label.clone()))
                });
                let code_follows = children
                    .get(ix + 1)
                    .is_some_and(|next| next.mark_runs().iter().any(|(range, mark)| mark.code && range.contains(&0)));
                Atom { words: node.text().into(), label, code_follows }
            } else {
                Atom::plain(ATOM.to_string().into())
            });
        } else {
            let text = node.text();
            atoms.extend(text.matches(ATOM).map(|word| Atom::plain(word.into())));
            let linked = node.mark_runs().iter().filter_map(|(range, mark)| Some((range, mark.link.clone()?)));
            links.extend(linked.map(|(range, link)| (shows.len() + range.start..shows.len() + range.end, link)));
            shows.push_str(text);
        }
    }
    let key = next_key(leaves);
    leaves.push(Leaf::with_atoms(shows, atoms).with_links(links));
    paragraph.with_leaf_key(key)
}

/// Ranges of its source are of its block's, and ranges of what it shows are of its leaf's text.
#[derive(Clone, Debug)]
pub(crate) struct TableCell {
    pub(crate) key: Option<u64>,
    paragraph: Paragraph,
    from: usize,
}

impl TableCell {
    /// Row by row, header first, keyed as [`keyed_table`] numbers them.
    pub(super) fn of(table: &Table, keys: Vec<Vec<Option<u64>>>, from: usize) -> Vec<Vec<Self>> {
        let rows = table.rows().zip(keys).map(|(cells, keys)| {
            cells.zip(keys).map(|(cell, key)| Self { key, paragraph: cell.clone(), from }).collect()
        });
        rows.collect()
    }

    pub(crate) fn says(&self) -> Option<Range<usize>> {
        self.paragraph.span().and_then(|span| self.within(span.start..span.end))
    }

    pub(crate) fn source_range(&self, shown: Range<usize>) -> Option<Range<usize>> {
        self.paragraph.source_range(shown).and_then(|source| self.within(source))
    }

    pub(crate) fn shown_range(&self, source: Range<usize>) -> Option<Range<usize>> {
        self.paragraph.rendered_range(source.start + self.from..source.end + self.from)
    }

    fn within(&self, source: Range<usize>) -> Option<Range<usize>> {
        Some(source.start.checked_sub(self.from)?..source.end.checked_sub(self.from)?)
    }
}

/// A cell can't be keyed in place, so the table is made again from its cells.
pub(super) fn keyed_table(
    table: &Table,
    leaves: &mut Vec<Leaf>,
    prompt: Option<usize>,
) -> (Table, Vec<Vec<Option<u64>>>) {
    let mut keyed = Vec::new();
    let mut keys = Vec::new();
    for row in table.rows() {
        let (row, row_keys): (Vec<_>, Vec<_>) = row
            .map(|cell| {
                let key = next_key(leaves);
                let keyed = leaf(cell.clone(), leaves, prompt);
                (keyed, (next_key(leaves) != key).then_some(key))
            })
            .unzip();
        keyed.push(row);
        keys.push(row_keys);
    }
    (Table::new(keyed, table.column_aligns().to_vec()), keys)
}

fn next_key(leaves: &[Leaf]) -> u64 {
    u64::try_from(leaves.len()).unwrap_or(u64::MAX)
}
