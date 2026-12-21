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
    leading_space: bool,
}

impl Run {
    /// The kit merges each styled span into a single run. It folds whitespace against preceding text only
    /// at the start of that run. Only a break on its own starts a new line for this purpose.
    fn append(&mut self, source: &str, nodes: &[Node], merged: bool) {
        for node in nodes {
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
                Node::Html(tag) => {
                    if let Some(c) = html::inline(&tag.value) {
                        self.images += usize::from(c == ATOM);
                        self.text.push(c);
                    }
                }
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
                let line_break = matches!(node, Node::Break(_) | Node::Html(_)) && self.text.ends_with('\n');
                self.trim = !merged && (line_break || self.text.ends_with([' ', '\t']));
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
