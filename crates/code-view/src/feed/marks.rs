use std::ops::Range;
use std::rc::Rc;

use gpui_kit::base::input::{LineDecoration, LineDecorationProvider, RangeDecoration, RangeDecorationStyle};
use gpui_kit::{App, Hsla};

use super::{Change, Feed, Tint};

/// Each tinted line's band, across the gutter and the code, asked for the lines in view on every frame.
pub(crate) struct Tints(pub(crate) Rc<Feed>);

impl LineDecorationProvider for Tints {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let tints = &self.0.tints;
        let first = tints.partition_point(|(line, _)| *line < rows.start);
        let tinted = tints[first..].iter().take_while(|(line, _)| *line < rows.end);
        tinted.map(|(line, tint)| LineDecoration::new(*line).with_background(colour_of_tint(*tint, cx))).collect()
    }
}

/// The colour of a tinted line's band.
pub(super) fn colour_of_tint(tint: Tint, cx: &App) -> Hsla {
    match tint {
        Tint::Changed(change) => look::Strength::Soft.of(colour_of(change, cx)),
        Tint::Marked => look::colors(cx).selection(),
        Tint::Filler => look::Strength::Strong.of(look::colors(cx).inset),
    }
}

/// The words that changed, tinted under the text's colours, more strongly than their lines.
pub(crate) fn words(feed: &Feed, cx: &App) -> Vec<RangeDecoration> {
    let word = |(range, change): &(Range<usize>, Change)| {
        let colour = look::Strength::Strong.of(colour_of(*change, cx));
        RangeDecoration::new(range.clone()).with_style(RangeDecorationStyle::Fill).with_color(colour)
    };
    feed.words.iter().map(word).collect()
}

fn colour_of(change: Change, cx: &App) -> Hsla {
    match change {
        Change::Added => look::colors(cx).added,
        Change::Removed => look::colors(cx).removed,
    }
}
