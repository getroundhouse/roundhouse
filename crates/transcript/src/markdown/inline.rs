use std::fmt::Write as _;
use std::sync::Arc;

use markdown::ParseOptions;
use markdown::mdast::Node;

use super::{html, spaces, unless_it_panics};

/// The kit gives each inline object one character. Chips say their link text and images keep this character.
pub const ATOM: char = '\u{FFFC}';

/// The chip draws a single line and can fall back to its destination. Find follows the link's Markdown
/// label even when the client draws that label as a chip.
pub struct Chip {
    pub words: String,
    pub label: Option<Label>,
}

/// A leading space in prose folds against the preceding word's space. One in code always stays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    text: Arc<str>,
    leading_space: bool,
}

impl Label {
    pub fn text(&self, trim: bool) -> &str {
        if trim && self.leading_space { self.text.trim_prefix(' ') } else { &self.text }
    }
}

impl Chip {
    pub fn new(source: &str, node: &Node, fallback: &str) -> Self {
        let words = node.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
        let words = if words.is_empty() { fallback.to_owned() } else { words };
        let mut run = Run::default();
        run.append(source, std::slice::from_ref(node), false);
        let label = (run.text != words).then(|| Label { text: run.text.into(), leading_space: run.leading_space });
        Self { words, label }
    }
}

pub(super) fn leaf(source: &str, nodes: &[Node], text: String, emit: &mut dyn FnMut(&str)) {
    let mut run = Run { text, trim: true, ..Run::default() };
    run.append(source, nodes, false);
    if run.images == 0 || run.text.len() != run.images * ATOM.len_utf8() {
        emit(&run.text);
    }
}

#[derive(Default)]
struct Run {
    text: String,
    images: usize,
    trim: bool,
    quotes: html::Quotes,
    leading_space: bool,
}

impl Run {
    /// A line break splits a styled run too. Other spaces fold against preceding text only between runs.
    fn append(&mut self, source: &str, nodes: &[Node], merged: bool) {
        let mut unpaired = None;
        for (index, node) in nodes.iter().enumerate() {
            let before = self.text.len();
            match node {
                Node::Text(run) => {
                    spaces::append(&mut self.text, &run.value, self.trim);
                    if before == 0 {
                        self.leading_space = self.text.starts_with(' ');
                    }
                }
                Node::Break(_) => self.text.push('\n'),
                Node::InlineCode(code) => self.text.push_str(&code.value),
                Node::InlineMath(math) => {
                    let span = math.position.as_ref().and_then(|p| source.get(p.start.offset..p.end.offset));
                    self.dollars(span.unwrap_or(&math.value), merged);
                }
                Node::Image(_) | Node::ImageReference(_) => {
                    self.images += 1;
                    self.text.push(ATOM);
                }
                Node::Html(tag) => self.tag(&tag.value, nodes, index, &mut unpaired),
                Node::FootnoteReference(reference) => {
                    let _ = write!(self.text, "[{}]", reference.identifier);
                }
                Node::Delete(_) | Node::Emphasis(_) | Node::Strong(_) | Node::Link(_) | Node::LinkReference(_) => {
                    if let Some(children) = node.children() {
                        self.append(source, children, true);
                    }
                }
                Node::Paragraph(p) => self.append(source, &p.children, false),
                // Only paragraphs of a footnote contribute words. Its other blocks have no inline rendering.
                Node::Root(_)
                | Node::List(_)
                | Node::ListItem(_)
                | Node::Blockquote(_)
                | Node::Code(_)
                | Node::Table(_)
                | Node::TableRow(_)
                | Node::TableCell(_)
                | Node::Heading(_)
                | Node::Math(_)
                | Node::ThematicBreak(_)
                | Node::Definition(_)
                | Node::FootnoteDefinition(_)
                | Node::MdxJsxFlowElement(_)
                | Node::MdxJsxTextElement(_)
                | Node::MdxjsEsm(_)
                | Node::MdxTextExpression(_)
                | Node::MdxFlowExpression(_)
                | Node::Toml(_)
                | Node::Yaml(_) => {}
            }
            if self.text.len() != before {
                self.trim = self.text.ends_with('\n') || (!merged && self.text.ends_with([' ', '\t']));
            }
        }
    }

    fn tag(&mut self, tag: &str, nodes: &[Node], index: usize, unpaired: &mut Option<Vec<usize>>) {
        if let Some(c) = html::inline(tag, &mut self.quotes) {
            self.images += usize::from(c == ATOM);
            self.text.push(c);
            if matches!(c, '“' | '‘')
                && (tag.ends_with("/>")
                    || unpaired.get_or_insert_with(|| unpaired_quotes(nodes)).binary_search(&index).is_ok())
            {
                self.text.extend(self.quotes.mark(false));
            }
        }
    }

    /// With no math plugin, the kit keeps both dollar signs and reads any markup between them as prose.
    fn dollars(&mut self, literal: &str, merged: bool) {
        if (literal.contains(['<', '*', '_', '[', '`', '~', '\\', '!', '&'])
            || literal.contains("://")
            || literal.contains("www."))
            && let Some(Node::Root(root)) = unless_it_panics(|| markdown::to_mdast(literal, &ParseOptions::gfm()))
            && let [Node::Paragraph(p)] = root.children.as_slice()
            && p.children.iter().any(|node| !matches!(node, Node::Text(_)))
        {
            self.append(literal, &p.children, merged);
        } else {
            self.text.push_str(literal);
        }
    }
}

/// A lone opening tag is a complete HTML fragment, so the kit draws both marks there.
/// Only sibling tags can form a pair in Markdown.
fn unpaired_quotes(nodes: &[Node]) -> Vec<usize> {
    let mut open = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let Node::Html(tag) = node else { continue };
        let name = tag.value.split([' ', '\t', '\r', '\n', '>']).next().unwrap_or_default();
        if name.eq_ignore_ascii_case("</q") {
            open.pop();
        } else if name.eq_ignore_ascii_case("<q") && !tag.value.ends_with("/>") {
            open.push(index);
        }
    }
    open
}
