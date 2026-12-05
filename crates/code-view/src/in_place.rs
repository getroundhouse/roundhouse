//! A text shown again is changed by edits from what's shown, rather than replaced, so the editor keeps what's selected
//! and where it's scrolled to around what changed.

use std::ops::Range;
use std::time::Duration;

use similar::{DiffOp, TextDiff};

/// Two texts that differ throughout take a line diff a long time to compare closely. After this, it gives coarser
/// edits, which keep less of the view in place but are still right.
const CLOSE_LOOK: Duration = Duration::from_millis(200);

/// The lines of `new` that differ from `old`, as replacements of byte ranges of `old`, in order and not touching. It
/// can take a moment, so it's for a background thread.
pub(crate) fn edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let diff = TextDiff::configure().timeout(CLOSE_LOOK).diff_lines(old, new);
    let starts = |lines: &[&str]| -> Vec<usize> {
        lines
            .iter()
            .scan(0, |at, line| Some(std::mem::replace(at, *at + line.len())))
            .chain([text_len(lines)])
            .collect()
    };
    let (old_starts, new_starts) = (starts(diff.old_slices()), starts(diff.new_slices()));
    let mut edits: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for op in diff.ops() {
        if let DiffOp::Equal { .. } = op {
            continue;
        }
        let (old_lines, new_lines) = (op.old_range(), op.new_range());
        let old_range = old_starts[old_lines.start]..old_starts[old_lines.end];
        let new_range = new_starts[new_lines.start]..new_starts[new_lines.end];
        match edits.last_mut() {
            Some((last_old, last_new)) if last_old.end == old_range.start => {
                last_old.end = old_range.end;
                last_new.end = new_range.end;
            }
            Some(_) | None => edits.push((old_range, new_range)),
        }
    }
    edits.into_iter().map(|(old_range, new_range)| (old_range, new[new_range].to_string())).collect()
}

fn text_len(lines: &[&str]) -> usize {
    lines.iter().map(|line| line.len()).sum()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::edits;

    fn applied(old: &str, edits: &[(std::ops::Range<usize>, String)]) -> String {
        let mut text = old.to_string();
        for (range, new) in edits.iter().rev() {
            text.replace_range(range.clone(), new);
        }
        text
    }

    #[test]
    fn only_the_lines_that_changed_are_edited() {
        let old = "one\ntwo\nthree\nfour\n";
        let new = "one\n2\nthree\nfour\nfive\n";

        assert_eq!(edits(old, new), [(4..8, "2\n".to_string()), (19..19, "five\n".to_string())]);
        assert!(edits(old, old).is_empty());
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        /// The edits make the new text of the old, in order and apart, whatever changed.
        #[test]
        fn the_edits_make_the_new_text(
            old in proptest::collection::vec("[abc]{0,3}\n?", 0..12),
            new in proptest::collection::vec("[abc]{0,3}\n?", 0..12),
        ) {
            let (old, new) = (old.concat(), new.concat());

            let edits = edits(&old, &new);

            prop_assert_eq!(applied(&old, &edits), new);
            prop_assert!(edits.windows(2).all(|pair| pair[0].0.end < pair[1].0.start));
        }
    }
}
