use std::ops::Range;

use gpui_kit::base::input::InputEdit;
use gpui_kit::{HighlightStyle, Hsla};

/// The spans of a text that have a colour, in order and not overlapping.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Coloured(look::Spans<Hsla>);

impl Coloured {
    pub(crate) fn new(spans: look::Spans<Hsla>) -> Self {
        Self(spans)
    }

    /// Moves the spans after each edit by what it changed the length by, so they keep their colours until the text's
    /// new ones are worked out. What an edit replaced loses its colours. The edits are in order, none overlapping,
    /// each where it is in the text before any of them, as edits made together are. That takes one pass over the
    /// spans, however many edits there are, since a file read again can change many places at once.
    pub(crate) fn edited(&mut self, edits: &[InputEdit]) {
        debug_assert!(edits.windows(2).all(|pair| pair[0].old_end_byte <= pair[1].start_byte), "{edits:?}");
        let mut spans = Vec::with_capacity(self.0.len());
        // The edits before `first` are before every span left, and changed the length by `added` less `removed`.
        let (mut first, mut added, mut removed) = (0, 0, 0);
        for (span, color) in std::mem::take(&mut self.0) {
            while let Some(edit) =
                edits.get(first).filter(|e| e.old_end_byte <= span.start && e.start_byte < span.start)
            {
                let (more, less) = changed_by(edit);
                (added, removed) = (added + more, removed + less);
                first += 1;
            }
            // What's left of the span between the edits in it, each part moved by the edits before it.
            let (mut at, mut added, mut removed) = (span.start, added, removed);
            for edit in edits[first..].iter().take_while(|edit| edit.start_byte < span.end) {
                if edit.start_byte > at {
                    spans.push((at + added - removed..edit.start_byte + added - removed, color));
                }
                at = edit.old_end_byte;
                let (more, less) = changed_by(edit);
                (added, removed) = (added + more, removed + less);
            }
            if span.end > at {
                spans.push((at + added - removed..span.end + added - removed, color));
            }
        }
        self.0 = spans;
    }

    /// Styles that cover the whole of `range`, the parts with no colour in the default style, as the editor asks.
    pub(crate) fn styles(&self, range: &Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let first = self.0.partition_point(|(span, _)| span.end <= range.start);
        let mut styles = Vec::new();
        let mut at = range.start;
        for (span, color) in self.0[first..].iter().take_while(|(span, _)| span.start < range.end) {
            let (start, end) = (span.start.max(range.start), span.end.min(range.end));
            if start > at {
                styles.push((at..start, HighlightStyle::default()));
            }
            styles.push((start..end, HighlightStyle::from(*color)));
            at = end;
        }
        if at < range.end {
            styles.push((at..range.end, HighlightStyle::default()));
        }
        styles
    }
}

/// What an edit puts in the text, and what it takes out, in bytes.
fn changed_by(edit: &InputEdit) -> (usize, usize) {
    (edit.new_end_byte - edit.start_byte, edit.old_end_byte - edit.start_byte)
}
