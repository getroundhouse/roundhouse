use std::collections::HashSet;

use ::transcript::markdown::{Chip, Label};
use gpui_kit::base::text::editor_host::{BlockNode, InlineNode, Paragraph};
use gpui_kit::component::text::markdown_ast::Node;
use gpui_kit::component::text::{MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin};
use parking_lot::Mutex;
use protocol::link::Link;
use protocol::model::{IssueNumber, ReferenceAsk};

use super::addresses::addressed;

pub(crate) const REFERENCE: &str = "reference";

/// Repository in lower case, since GitHub's names ignore case.
pub(crate) type Seen = (String, IssueNumber);

pub(crate) fn named(node: &InlineNode) -> bool {
    node.as_custom().is_some_and(|custom| custom.name() == REFERENCE)
}

#[derive(Clone, Debug)]
pub(crate) struct Local {
    pub(crate) link: Option<Link>,
    pub(super) at: usize,
    pub(crate) label: Option<Label>,
}

#[derive(Clone, Debug)]
pub(crate) struct Named {
    pub(crate) ask: ReferenceAsk,
    /// Whether it's the first mention, which shows its title.
    pub(crate) first: bool,
    /// In the whole text, so repeat mentions in incrementally parsed blocks never share an ID.
    pub(super) at: usize,
    pub(crate) label: Option<Label>,
}

/// Has `extensions` read references too, with `seen` already linked in the blocks before `from`.
pub(crate) fn reading(extensions: MarkdownExtensions, from: usize, seen: HashSet<Seen>) -> MarkdownExtensions {
    extensions.plugin(ReadsReferences { from, named: Some(Mutex::new(seen)) })
}

pub(crate) fn local_links(extensions: MarkdownExtensions, from: usize) -> MarkdownExtensions {
    extensions.plugin(ReadsReferences { from, named: None })
}

/// The mentions in `blocks`, so a parse of what follows them knows which mentions are not first.
pub(crate) fn seen_in(blocks: &[BlockNode]) -> HashSet<Seen> {
    let mut seen = HashSet::new();
    collect_blocks(blocks, &mut seen);
    seen
}

fn collect_blocks(blocks: &[BlockNode], seen: &mut HashSet<Seen>) {
    for block in blocks {
        match block {
            BlockNode::Root { children, .. }
            | BlockNode::Blockquote { children, .. }
            | BlockNode::List { children, .. }
            | BlockNode::ListItem { children, .. } => collect_blocks(children, seen),
            BlockNode::Paragraph(paragraph) | BlockNode::Heading { children: paragraph, .. } => {
                collect_paragraph(paragraph, seen);
            }
            BlockNode::Table(table) => {
                for row in table.rows() {
                    for cell in row {
                        collect_paragraph(cell, seen);
                    }
                }
            }
            BlockNode::CodeBlock(_)
            | BlockNode::Custom { .. }
            | BlockNode::Break { .. }
            | BlockNode::HorizontalRule { .. }
            | BlockNode::Definition { .. }
            | BlockNode::Unknown
            | _ => {}
        }
    }
}

fn collect_paragraph(paragraph: &Paragraph, seen: &mut HashSet<Seen>) {
    for node in paragraph.children() {
        if let Some(custom) = node.as_custom().filter(|custom| custom.name() == REFERENCE)
            && let Some(named) = custom.data::<Named>()
        {
            seen.insert(seen_key(&named.ask));
        }
    }
}

fn seen_key(ask: &ReferenceAsk) -> Seen {
    (ask.repository.as_str().to_ascii_lowercase(), ask.number)
}

struct ReadsReferences {
    from: usize,
    /// The mentions named so far, as the kit reads the text from its start.
    named: Option<Mutex<HashSet<Seen>>>,
}

impl MarkdownPlugin for ReadsReferences {
    fn name(&self) -> &str {
        REFERENCE
    }

    /// A link to an issue or a pull request, whose text is the link's words as the kit draws them, each run of white
    /// space one space, or its address if it has none, such as one whose words are an image.
    fn parse(&self, node: &Node, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let url = cx.link_destination(node)?;
        let at = self.from + cx.offset() + node.position().map_or(0, |pos| pos.start.offset);
        if Link::uses_scheme(url) {
            let link = url.parse::<Link>().ok();
            let Chip { words, label } = Chip::new(cx.source(), node, url);
            return Some(MarkdownNode::new(REFERENCE, Local { link, at, label }).text(words));
        }
        let ask = addressed(url)?;
        let first = self.named.as_ref()?.lock().insert(seen_key(&ask));
        let Chip { words, label } = Chip::new(cx.source(), node, url);
        Some(MarkdownNode::new(REFERENCE, Named { ask, first, at, label }).text(words))
    }
}

#[cfg(test)]
pub(crate) fn parsed_at(node: &InlineNode) -> Option<(String, bool, usize)> {
    let custom = node.as_custom().filter(|custom| custom.name() == REFERENCE)?;
    let named = custom.data::<Named>()?;
    Some((format!("{}#{}", named.ask.repository.as_str(), named.ask.number), named.first, named.at))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::base::text::editor_host::{BlockNode, parse_markdown};

    use super::*;

    #[test]
    fn a_prompt_only_converts_roundhouse_links_and_keeps_retired_links_as_words() {
        let source = "[Chat](roundhouse://chat/c) [Ask](roundhouse://chat/c/question/q) \
                      [Edit](roundhouse://chat/c/queued/p) [Stop](roundhouse://follow/old) [Issue](https://github.com/o/r/issues/1) `[A](roundhouse://workspace/w)`";
        let blocks = parse_markdown(source, Arc::new(local_links(MarkdownExtensions::default(), 0))).unwrap();
        let BlockNode::Paragraph(line) = &blocks[0] else { panic!("a paragraph") };
        let links: Vec<_> = line
            .children()
            .iter()
            .filter_map(|node| {
                let custom = node.as_custom()?;
                let local = custom.data::<Local>()?;
                Some((node.text().to_string(), local.link.clone()))
            })
            .collect();
        assert_eq!(
            links,
            [
                ("Chat".into(), Some(Link::Session("c".into()))),
                ("Ask".into(), None),
                ("Edit".into(), None),
                ("Stop".into(), None)
            ]
        );
    }

    fn named_in(source: &str) -> Vec<(String, String, bool)> {
        let blocks = parse_markdown(source, Arc::new(reading(MarkdownExtensions::default(), 0, HashSet::new())))
            .expect("parsed");
        let mut found = Vec::new();
        for block in &blocks {
            let BlockNode::Paragraph(paragraph) = block else { continue };
            for node in paragraph.children().iter().filter(|node| named(node)) {
                let named = node.as_custom().and_then(MarkdownNode::data::<Named>).expect("a reference's node");
                let ask = format!("{}#{}", named.ask.repository.as_str(), named.ask.number);
                found.push((node.text().to_string(), ask, named.first));
            }
        }
        found
    }

    fn linked(words: &str, ask: &str, first: bool) -> (String, String, bool) {
        (words.to_string(), ask.to_string(), first)
    }

    #[test]
    fn a_link_to_an_issue_or_a_pull_request_is_one_whatever_its_words() {
        let source = "See [#12](https://github.com/o/r/pull/12), [the\nfix](https://github.com/o/r/pull/12), \
                      [`#3`](https://github.com/o/r/issues/3), [**#3**](https://github.com/O/R/issues/3), \
                      [![A badge](badge.png)](https://github.com/o/r/pull/5) and <https://github.com/a/b/pull/4>.";
        assert_eq!(
            named_in(source),
            [
                linked("#12", "o/r#12", true),
                linked("the fix", "o/r#12", false),
                linked("#3", "o/r#3", true),
                linked("#3", "O/R#3", false),
                linked("https://github.com/o/r/pull/5", "o/r#5", true),
                linked("https://github.com/a/b/pull/4", "a/b#4", true),
            ]
        );
    }

    #[test]
    fn a_number_alone_or_a_link_elsewhere_is_not_one() {
        for source in [
            "Fixed in #12 and o/r#41.",
            "[see #4](https://example.com)",
            "[the fix](https://github.com/o/r/pull/3/files)",
            "Run `open https://github.com/o/r/pull/3`",
        ] {
            assert_eq!(named_in(source), [], "{source}");
        }
    }
}
