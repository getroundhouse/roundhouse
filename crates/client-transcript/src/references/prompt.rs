//! A prompt carries a pasted address as plain text. Give it the same chip and click target as a Markdown link,
//! keeping its address as the words that selection, copy and find see.

use std::ops::Range;

use gpui_kit::base::text::editor_host::{InlineNode, LinkMark, Paragraph, TextMark};
use gpui_kit::component::text::MarkdownNode;

use super::reading::{Local, REFERENCE};
use crate::texts::ATOM;

pub(crate) fn prompt_links(paragraph: Paragraph, from: usize) -> Paragraph {
    let mut output: Option<Paragraph> = None;
    let mut offset = 0;
    for (index, node) in paragraph.children().iter().enumerate() {
        if node.as_custom().is_some() || node.as_image().is_some() {
            if let Some(output) = &mut output {
                output.push(node.clone());
            }
            offset += ATOM.len_utf8();
            continue;
        }
        let text = node.text();
        let mut after = 0;
        for (range, link) in client_ui::references::prompt_links::in_text(text) {
            if node.mark_runs().iter().any(|(span, mark)| {
                (mark.code || mark.link.is_some()) && span.start < range.end && range.start < span.end
            }) {
                continue;
            }
            let output = output.get_or_insert_with(|| {
                let mut line = Paragraph::default();
                for earlier in &paragraph.children()[..index] {
                    line.push(earlier.clone());
                }
                line
            });
            push_text(output, node, after..range.start);
            let rendered = offset + range.start..offset + range.end;
            let at = from
                + paragraph.source_range(rendered.clone()).map_or_else(
                    || paragraph.span().map_or(0, |span| span.start) + rendered.start,
                    |source| source.start,
                );
            let local = Local { link: Some(link), at, label: None };
            let url = &text[range.clone()];
            let chip = MarkdownNode::new(REFERENCE, local).text(url);
            let mark = LinkMark { url: url.to_owned().into(), identifier: None, title: None };
            output.push(InlineNode::custom(chip).marks(vec![(0..url.len(), TextMark::default().link(mark))]));
            after = range.end;
        }
        if let Some(output) = &mut output {
            push_text(output, node, after..text.len());
        }
        offset += text.len();
    }
    output.unwrap_or(paragraph)
}

fn push_text(output: &mut Paragraph, node: &InlineNode, part: Range<usize>) {
    if part.start == 0 && part.end == node.text().len() {
        output.push(node.clone());
    } else if !part.is_empty() {
        let marks = node.mark_runs().iter().filter_map(move |(range, mark)| {
            let start = range.start.max(part.start);
            let end = range.end.min(part.end);
            (start < end).then(|| (start - part.start..end - part.start, mark.clone()))
        });
        output.push(InlineNode::new(&node.text()[part]).marks(marks.collect()));
    }
}
