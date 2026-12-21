use std::panic::UnwindSafe;

use markdown::ParseOptions;
use markdown::mdast::Node;

use super::{html, images_apart, inline};

/// Calls `emit` in reading order. A match can span styles and links within a leaf.
pub fn visit(source: &str, emit: &mut dyn FnMut(&str)) {
    let source = images_apart(source);
    let root = unless_it_panics(|| {
        let mut options = ParseOptions::gfm();
        options.constructs.math_flow = true;
        options.constructs.math_text = true;
        markdown::to_mdast(&source, &options)
    });
    if let Some(root) = root {
        blocks(&source, &root, emit);
    } else {
        // The kit reads each line as plain text and keeps the breaks in a single paragraph.
        let mut text = String::new();
        for (at, line) in source.split('\n').enumerate() {
            if at > 0 {
                text.push('\n');
            }
            super::spaces::append(&mut text, line, true);
        }
        emit(&text);
    }
}

/// `markdown` 1.0.0 panics on some inputs. Both Find and drawing fall back to plain text.
pub fn unless_it_panics<T, E>(parse: impl FnOnce() -> Result<T, E> + UnwindSafe) -> Option<T> {
    std::panic::catch_unwind(parse).ok()?.ok()
}

fn blocks(source: &str, node: &Node, emit: &mut dyn FnMut(&str)) {
    match node {
        Node::Root(_) | Node::List(_) | Node::ListItem(_) | Node::Blockquote(_) => {
            for child in node.children().into_iter().flatten() {
                blocks(source, child, emit);
            }
        }
        Node::Paragraph(p) => inline::leaf(source, &p.children, String::new(), emit),
        Node::Heading(h) => inline::leaf(source, &h.children, String::new(), emit),
        Node::FootnoteDefinition(footnote) => {
            inline::leaf(source, &footnote.children, format!("[{}]: ", footnote.identifier), emit);
        }
        Node::Code(code) => emit(&code.value),
        Node::Math(math) => emit(&math.value),
        Node::Html(html) => html::blocks(&html.value, emit),
        Node::Table(table) => {
            for row in &table.children {
                let Node::TableRow(row) = row else { continue };
                for cell in row.children.iter().take(table.align.len()) {
                    if let Node::TableCell(cell) = cell {
                        inline::leaf(source, &cell.children, String::new(), emit);
                    }
                }
            }
        }
        Node::ThematicBreak(_)
        | Node::Definition(_)
        | Node::Break(_)
        | Node::InlineCode(_)
        | Node::InlineMath(_)
        | Node::Delete(_)
        | Node::Emphasis(_)
        | Node::FootnoteReference(_)
        | Node::Image(_)
        | Node::ImageReference(_)
        | Node::Link(_)
        | Node::LinkReference(_)
        | Node::Strong(_)
        | Node::Text(_)
        | Node::TableRow(_)
        | Node::TableCell(_)
        | Node::MdxJsxFlowElement(_)
        | Node::MdxJsxTextElement(_)
        | Node::MdxjsEsm(_)
        | Node::MdxTextExpression(_)
        | Node::MdxFlowExpression(_)
        | Node::Toml(_)
        | Node::Yaml(_) => {}
    }
}
