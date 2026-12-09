//! A text shown again is changed by edits from what's shown, rather than replaced, so the editor keeps what's selected
//! and where it's scrolled to around what changed.

use std::collections::HashMap;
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

/// The lines of `new` that aren't in `old`, as replacements of byte ranges of `old`, matched by the key the host gave
/// each line rather than by their text, so a line put in beside one with the same text goes where the host put it. A
/// line whose key is in both but whose text changed is replaced. Keys are matched in order, so one that moved is
/// replaced too. It's one pass over each text. Each text has a key for each of its lines, as
/// [`crate::Lines::with_feed`] makes sure.
pub(crate) fn edits_by_key(old: &str, old_keys: &[u64], new: &str, new_keys: &[u64]) -> Vec<(Range<usize>, String)> {
    let (old_lines, new_lines) = (line_ranges(old), line_ranges(new));
    debug_assert!(old_lines.len() == old_keys.len() && new_lines.len() == new_keys.len(), "a key for each line");
    let mut at_in_new: HashMap<u64, usize> = HashMap::with_capacity(new_keys.len());
    for (line, key) in new_keys.iter().enumerate().rev() {
        at_in_new.insert(*key, line);
    }
    // Each line both have, as (its line in `old`, its line in `new`), in order in both.
    let mut kept: Vec<(usize, usize)> = Vec::new();
    for (line, key) in old_keys.iter().enumerate() {
        let Some(&there) = at_in_new.get(key) else { continue };
        let after_the_last = kept.last().is_none_or(|(_, last)| there > *last);
        if after_the_last && old[old_lines[line].clone()] == new[new_lines[there].clone()] {
            kept.push((line, there));
        }
    }
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut from = (0, 0);
    for (old_at, new_at) in kept.into_iter().chain([(old_lines.len(), new_lines.len())]) {
        if (old_at, new_at) != from {
            let (range, text) = replaced(old, &old_lines, from.0..old_at, new, &new_lines, from.1..new_at);
            // Either side of an empty line both have, the edits touch, and go in as one.
            match edits.last_mut() {
                Some((last, put)) if last.end == range.start => {
                    last.end = range.end;
                    put.push_str(&text);
                }
                Some(_) | None => edits.push((range, text)),
            }
        }
        from = (old_at + 1, new_at + 1);
    }
    edits
}

/// How many lines `text` has, as [`line_ranges`] finds them.
pub(crate) fn line_count(text: &str) -> usize {
    text.matches('\n').count() + 1
}

/// Each line's bytes, without the line break after it. An empty text is one empty line, as an editor shows it.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut start = 0;
    let mut lines: Vec<Range<usize>> = text
        .match_indices('\n')
        .map(|(at, _)| {
            let line = start..at;
            start = at + 1;
            line
        })
        .collect();
    lines.push(start..text.len());
    lines
}

/// The edit that takes lines `gone` of `old` out and puts lines `put` of `new` in their place, between whole lines.
fn replaced(
    old: &str,
    old_lines: &[Range<usize>],
    gone: Range<usize>,
    new: &str,
    new_lines: &[Range<usize>],
    put: Range<usize>,
) -> (Range<usize>, String) {
    let joined = |lines: &[Range<usize>], range: &Range<usize>| lines[range.start].start..lines[range.end - 1].end;
    match (gone.is_empty(), put.is_empty()) {
        (false, false) => (joined(old_lines, &gone), new[joined(new_lines, &put)].to_string()),
        // Put in before the line after, or after the last.
        (true, false) if gone.start < old_lines.len() => {
            let at = old_lines[gone.start].start;
            (at..at, format!("{}\n", &new[joined(new_lines, &put)]))
        }
        (true, _) => (old.len()..old.len(), format!("\n{}", &new[joined(new_lines, &put)])),
        // Taken out with the line break after them, or before them at the end.
        (false, true) if gone.end < old_lines.len() => {
            (old_lines[gone.start].start..old_lines[gone.end].start, String::new())
        }
        (false, true) if gone.start > 0 => (old_lines[gone.start - 1].end..old.len(), String::new()),
        (false, true) => (0..old.len(), String::new()),
    }
}

fn text_len(lines: &[&str]) -> usize {
    lines.iter().map(|line| line.len()).sum()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::{edits, edits_by_key};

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

    /// Lines opened straight above a line with the same text go above it, where the host put them, rather than below
    /// it, where a text diff slides them.
    #[test]
    fn lines_put_in_beside_the_same_text_go_where_their_keys_say() {
        let (old, new) = ("A\n}\nB", "A\n}\nB\nX\nB");

        let by_key = edits_by_key(old, &[1, 2, 3], new, &[1, 2, 10, 11, 3]);

        assert_eq!(by_key, [(4..4, "B\nX\n".to_string())], "before the old B");
        assert_eq!(applied(old, &by_key), new);
    }

    /// Lines are matched by their keys, so lines with a key short, which couldn't be, aren't made.
    #[test]
    #[should_panic(expected = "1 keys for 2 lines")]
    fn lines_without_a_key_for_each_line_are_refused() {
        let feed = crate::Feed { keys: vec![1], ..crate::Feed::default() };

        let _ = crate::Lines::new("a\nb", crate::Colours::Plain).with_feed(feed);
    }

    #[test]
    fn a_line_with_its_key_and_other_text_is_replaced() {
        let by_key = edits_by_key("a\nb\nc", &[1, 2, 3], "a\nB\nc", &[1, 2, 3]);

        assert_eq!(by_key, [(2..3, "B".to_string())]);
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

        /// Matched by keys, from texts whose lines repeat, the edits make the new text, in order and apart.
        #[test]
        fn the_edits_by_key_make_the_new_text(
            old_lines in proptest::sample::subsequence((0..24usize).collect::<Vec<_>>(), 1..12),
            new_lines in proptest::sample::subsequence((0..24usize).collect::<Vec<_>>(), 1..12),
            texts in proptest::collection::vec("[ab]?", 24),
        ) {
            // Each line is keyed by where it is in `texts`, and keeps its text unless it's odd and changed.
            let text = |lines: &[usize], changed: bool| {
                let line = |at: &usize| if changed && at % 2 == 1 { format!("{}!", texts[*at]) } else { texts[*at].clone() };
                lines.iter().map(line).collect::<Vec<_>>().join("\n")
            };
            let keys = |lines: &[usize]| lines.iter().map(|at| *at as u64).collect::<Vec<_>>();
            let (old, new) = (text(&old_lines, false), text(&new_lines, true));
            let (old_keys, new_keys) = (keys(&old_lines), keys(&new_lines));

            let edits = edits_by_key(&old, &old_keys, &new, &new_keys);

            prop_assert_eq!(applied(&old, &edits), new);
            prop_assert!(edits.windows(2).all(|pair| pair[0].0.end < pair[1].0.start));
        }
    }
}
