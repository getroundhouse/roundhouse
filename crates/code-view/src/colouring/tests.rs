use std::ops::Range;

use gpui_kit::base::input::{InputEdit, Point};
use gpui_kit::{HighlightStyle, hsla};
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::Coloured;

fn style(hue: f32) -> HighlightStyle {
    HighlightStyle { color: Some(hsla(hue, 0.5, 0.5, 1.0)), ..HighlightStyle::default() }
}

fn edit(start: usize, old_end: usize, new_end: usize) -> InputEdit {
    let point = Point::new(0, 0);
    InputEdit {
        start_byte: start,
        old_end_byte: old_end,
        new_end_byte: new_end,
        start_position: point,
        old_end_position: point,
        new_end_position: point,
    }
}

fn ranges(styles: &[(Range<usize>, HighlightStyle)]) -> Vec<Range<usize>> {
    styles.iter().map(|(range, _)| range.clone()).collect()
}

#[test]
fn what_s_asked_for_is_covered_with_plain_between_the_spans() {
    let coloured = Coloured::new(vec![(2..4, style(0.1)), (6..9, style(0.2))]);

    let styles = coloured.styles(&(3..8));

    assert_eq!(ranges(&styles), [3..4, 4..6, 6..8]);
    assert_eq!(styles[0].1, style(0.1));
    assert_eq!(styles[1].1, HighlightStyle::default());
    assert_eq!(coloured.styles(&(10..12)), [(10..12, HighlightStyle::default())], "past every span, plain");
}

#[test]
fn an_edit_moves_the_spans_after_it_and_takes_the_colour_of_what_it_replaced() {
    // `ab cd ef` with `cd` coloured and its `d` and the space after it replaced by `XYZ`.
    let mut coloured = Coloured::new(vec![(0..2, style(0.1)), (3..5, style(0.2)), (6..8, style(0.3))]);

    coloured.edited(&[edit(4, 6, 7)]);

    assert_eq!(ranges(&coloured.styles(&(0..9))), [0..2, 2..3, 3..4, 4..7, 7..9]);
    assert_eq!(coloured.styles(&(7..9))[0].1, style(0.3), "after it, moved by one");
}

#[test]
fn edits_made_together_move_the_spans_after_each() {
    // `ab cd ef`, with `X` put before `b`, the space after `cd` taken out and `!` put at the end.
    let mut coloured = Coloured::new(vec![(0..2, style(0.1)), (3..5, style(0.2)), (6..8, style(0.3))]);

    coloured.edited(&[edit(1, 1, 2), edit(5, 6, 5), edit(8, 8, 9)]);

    // `aXb cdef!`, with plain between the spans.
    assert_eq!(ranges(&coloured.styles(&(0..9))), [0..1, 1..2, 2..3, 3..4, 4..6, 6..8, 8..9]);
}

/// Edits from the last to the first, each where it is in the text before any of them, as edits made together are.
fn edits_made_together() -> impl Strategy<Value = Vec<(usize, usize, usize)>> {
    proptest::collection::btree_set(0usize..120, 0..12).prop_flat_map(|cuts| {
        let cuts: Vec<usize> = cuts.into_iter().collect();
        let count = cuts.len() / 2;
        (Just(cuts), proptest::collection::vec(0usize..6, count)).prop_map(|(cuts, lengths)| {
            cuts.as_chunks::<2>()
                .0
                .iter()
                .zip(lengths)
                .map(|(&[start, end], length)| (start, end, length))
                .rev()
                .collect()
        })
    })
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    /// What the editor asks for is covered exactly, in order, however the spans fall.
    #[test]
    fn the_styles_cover_what_s_asked_for(
        cuts in proptest::collection::btree_set(0usize..200, 0..20),
        start in 0usize..200,
        length in 1usize..100,
    ) {
        let cuts: Vec<usize> = cuts.into_iter().collect();
        let spans = cuts.as_chunks::<2>().0.iter().map(|&[start, end]| (start..end, style(0.1))).collect();
        let range = start..start + length;

        let styles = Coloured::new(spans).styles(&range);

        prop_assert_eq!(styles.first().map(|(span, _)| span.start), Some(range.start));
        prop_assert_eq!(styles.last().map(|(span, _)| span.end), Some(range.end));
        prop_assert!(styles.windows(2).all(|pair| pair[0].0.end == pair[1].0.start));
    }

    /// Moved in one pass, the spans are where moving them an edit at a time, as the edits were made, puts them.
    #[test]
    fn edits_made_together_move_the_spans_as_one_at_a_time_would(
        cuts in proptest::collection::btree_set(0usize..120, 0..20),
        made in edits_made_together(),
    ) {
        let cuts: Vec<usize> = cuts.into_iter().collect();
        let spans: Vec<_> = cuts.as_chunks::<2>().0.iter().map(|&[start, end]| (start..end, style(0.1))).collect();
        let edits: Vec<InputEdit> = made.iter().map(|&(start, end, length)| edit(start, end, start + length)).collect();
        let mut one_at_a_time = Coloured::new(spans.clone());
        for edit in &edits {
            one_at_a_time.edited(&[*edit]);
        }
        let mut together = Coloured::new(spans);

        together.edited(&edits.iter().rev().copied().collect::<Vec<_>>());

        prop_assert_eq!(together, one_at_a_time);
    }
}
