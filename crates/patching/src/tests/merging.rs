use std::fmt::Write as _;
use std::time::{Duration, Instant};

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::Index;
use proptest::test_runner::{Config, RngSeed};
use protocol::model::TextHash;

use crate::hunk::lines;
use crate::making::{MOST_DIFFING, changes};
use crate::merging::both_within;
use crate::{Applied, Patch, kept_over, merged};

const BASE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\n";

#[test]
fn a_change_to_the_next_line_merges_and_one_to_the_same_line_clashes() {
    let mine = BASE.replace("five", "FIVE");

    let next = merged(BASE, &BASE.replace("six", "SIX"), &mine);
    let same = merged(BASE, &BASE.replace("five", "5"), &mine);

    assert_eq!(next, Some(BASE.replace("five", "FIVE").replace("six", "SIX")));
    assert_eq!(same, None);
    assert_eq!(merged(BASE, &mine, &mine), Some(mine.clone()), "the same change on both sides");
}

#[test]
fn mine_wins_where_both_changed_a_line_and_their_other_lines_stay() {
    let theirs = BASE.replace("two", "2").replace("nine", "NINE");
    let mine = BASE.replace("two", "TWO");

    assert_eq!(merged(BASE, &theirs, &mine), None);
    assert_eq!(kept_over(BASE, &theirs, &mine), BASE.replace("two", "TWO").replace("nine", "NINE"));
}

/// Lines replaced by as many clash only where both replaced the same line, so mine wins only on that one.
#[test]
fn lines_replaced_one_for_one_clash_only_on_the_lines_both_replaced() {
    let base = "a\nb\nc\nd\ne\n";
    let (theirs, mine) = ("a\nB\nC\nD\ne\n", "a\nb\nX\nd\ne\n");

    assert_eq!(merged(base, theirs, mine), None);
    assert_eq!(kept_over(base, theirs, mine), "a\nB\nX\nD\ne\n");
    assert_eq!(merged(base, theirs, "a\nb\nc\nd\nE\n"), Some("a\nB\nC\nD\nE\n".to_string()));
}

/// Where theirs took lines away, or put in more or fewer than it took, no line of mine matches one of theirs, so mine
/// is kept across the whole run they share.
#[test]
fn where_a_run_can_t_be_matched_line_for_line_mine_is_kept_across_it() {
    let base = "a\nb\nc\nd\ne\n";
    let mine = "a\nb\nX\nd\ne\n";

    assert_eq!(kept_over(base, "a\ne\n", mine), mine, "theirs took the run away");
    assert_eq!(kept_over(base, "a\nB\nC\ne\n", mine), mine, "theirs put in fewer lines");
}

/// Lines put in where a change of the other's ends or starts go after or before it, so they don't clash with it.
#[test]
fn a_line_put_in_beside_the_other_s_change_merges_on_its_side_of_it() {
    let base = "a\nb\nc\nd\ne\n";

    assert_eq!(merged(base, "a\nB\nC\nD\ne\n", "a\nb\nX\nc\nd\ne\n"), Some("a\nB\nX\nC\nD\ne\n".to_string()));
    assert_eq!(merged(base, "a\nb\ne\n", "a\nb\nc\nd\nX\ne\n"), Some("a\nb\nX\ne\n".to_string()));
    assert_eq!(merged(base, "a\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\n"), Some(base.to_string()));
    let mine_took_c = "a\nb\nd\ne\n";
    assert_eq!(merged(base, "a\nB\nC\nD\ne\n", mine_took_c), None, "taking a line away changes it");
    assert_eq!(kept_over(base, "a\nB\nC\nD\ne\n", mine_took_c), "a\nB\nD\ne\n");
}

/// Where lines are put in among lines the other took away, or both put lines in at one place, which goes first can't
/// be told, so they clash, and mine wins.
#[test]
fn a_line_put_in_among_lines_taken_away_or_beside_one_put_in_clashes() {
    let base = "a\nb\nc\nd\ne\n";
    let among = "a\nb\nc\nX\nd\ne\n";
    let (theirs_too, mine_too) = ("a\nb\nT\nc\nd\ne\n", "a\nb\nX\nc\nd\ne\n");

    assert_eq!(merged(base, "a\ne\n", among), None);
    assert_eq!(kept_over(base, "a\ne\n", among), among);
    assert_eq!(merged(base, theirs_too, mine_too), None);
    assert_eq!(kept_over(base, theirs_too, mine_too), mine_too);
}

/// Theirs replaced a line with a line put in before it and the line changed, which its diff sees as one change of the
/// line, so a line mine put in before it goes first.
#[test]
fn a_line_put_in_before_a_line_replaced_by_more_goes_first() {
    let base = "a\nb\nc\n";

    assert_eq!(merged(base, "a\nT\nB\nc\n", "a\nX\nb\nc\n"), Some("a\nX\nT\nB\nc\n".to_string()));
}

/// Whether the merge ends with a line ending is merged apart from its lines, so the agent taking the last ending away
/// merges with a line the person put in at the end, and both putting it on is one change.
#[test]
fn the_last_ending_is_merged_apart_from_the_lines() {
    assert_eq!(merged("a\n", "a", "a\na\n"), Some("a\na".to_string()));
    assert_eq!(merged("a\nb", "a\nb\n", "A\nb\n"), Some("A\nb\n".to_string()), "both put it on");
}

/// A last line with no ending is merged as if it had the ending of the line before it, so a CRLF text's last line put
/// on and changed stays CRLF, and a text of one line as if it had the ending the base's lines have, or a line feed.
#[test]
fn an_unended_last_line_is_merged_with_the_ending_of_the_line_before_it() {
    assert_eq!(merged("a\r\nb", "a\r\nb\r\n", "A\r\nb"), Some("A\r\nb\r\n".to_string()));
    assert_eq!(merged("a\r\nb", "a\r\nB", "A\r\nb"), Some("A\r\nB".to_string()));
    assert_eq!(merged("a", "a\n", "a\nb\n"), Some("a\nb\n".to_string()));
    assert_eq!(merged("a", "a\r\n", "a"), Some("a\r\n".to_string()), "a one-line text's ending put on as CRLF");
}

#[test]
fn an_empty_text_on_either_side_merges_as_any_other() {
    assert_eq!(merged("", "a", ""), Some("a".to_string()));
    assert_eq!(merged("a\n", "", "a\n"), Some(String::new()));
    assert_eq!(merged("a\n", "a\n", ""), Some(String::new()));
    assert_eq!(merged("", "a", "b"), None, "both put a line in at the start");
    assert_eq!(kept_over("", "a", "b"), "b");
}

/// A diff cut short can put one side's lines at a run's edge in either order, so nothing merges, and keeping mine keeps
/// it whole.
#[test]
fn a_diff_cut_short_merges_nothing_and_keeps_mine_whole() {
    let base = "a\nb\nc\nd\ne\n";
    let (theirs, mine) = ("a\nB\nC\nD\ne\n", "a\nb\nc\nd\nE\n");

    assert_eq!(both_within(base, theirs, mine, Duration::ZERO), (None, mine.to_string()));
    let merge = "a\nB\nC\nD\nE\n".to_string();
    assert_eq!(both_within(base, theirs, mine, MOST_DIFFING), (Some(merge.clone()), merge));
}

/// A side made of `base` by `choices`, a line at a time: kept, taken away, replaced by one or two lines, or with one
/// put in before it, then a line put in at the end, and the last ending taken away or put on. Each line it puts in is
/// `tag` and a count, found nowhere else.
fn edited(base: &str, choices: &[u8], tag: char) -> String {
    let base_lines = lines(base);
    let mut made = String::new();
    let mut count = 0;
    let mut put_in = |made: &mut String| {
        _ = writeln!(made, "{tag}{count}");
        count += 1;
    };
    for (line, choice) in base_lines.iter().zip(choices) {
        match choice % 8 {
            0 => {}
            1 => put_in(&mut made),
            2 => {
                put_in(&mut made);
                put_in(&mut made);
            }
            3 => {
                put_in(&mut made);
                made.push_str(line);
            }
            _ => made.push_str(line),
        }
    }
    let (at_the_end, ending) = (choices[ENDS], choices[ENDS + 1]);
    if at_the_end % 3 == 0 {
        if !made.is_empty() && !made.ends_with('\n') {
            made.push('\n');
        }
        put_in(&mut made);
    }
    match ending % 6 {
        0 if made.ends_with('\n') => _ = made.pop(),
        1 if !made.is_empty() && !made.ends_with('\n') => made.push('\n'),
        _ => {}
    }
    made
}

/// Where in a side's choices its choices for the end are, after one for each line a base can have.
const ENDS: usize = 15;

/// Few kinds of line, so the base repeats lines, with CRLF among them, and sometimes no last line ending.
fn text() -> impl Strategy<Value = String> {
    let line = prop::sample::select(vec!["a\n", "b\n", "c\n", "a\r\n"]);
    let unended = prop::option::of(prop::sample::select(vec!["a", "b"]));
    (vec(line, 0..14), unended).prop_map(|(lines, last)| format!("{}{}", lines.concat(), last.unwrap_or_default()))
}

/// A base, and theirs and mine made of it.
fn three() -> impl Strategy<Value = (String, String, String)> {
    (text(), vec(any::<u8>(), ENDS + 2), vec(any::<u8>(), ENDS + 2))
        .prop_map(|(base, theirs, mine)| (edited(&base, &theirs, 't'), edited(&base, &mine, 'm'), base))
        .prop_map(|(theirs, mine, base)| (base, theirs, mine))
}

/// What applying the patch of `mine` to `theirs` makes, as the worker would, where it fits.
fn patched(base: &str, theirs: &str, mine: &str) -> Option<String> {
    let Some(patch) = Patch::between(base, mine) else { return Some(theirs.to_string()) };
    match patch.apply(theirs, &TextHash::of(base)) {
        Ok(Applied::AsMade(text) | Applied::OverChanges(text)) => Some(text),
        Err(_) => None,
    }
}

proptest! {
    #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

    /// Where the merge has no clash, keeping mine changes nothing, and where the worker's patch fits too, they agree.
    #[test]
    fn a_merge_with_no_clash_is_what_keeping_mine_and_the_worker_make((base, theirs, mine) in three()) {
        if let Some(merge) = merged(&base, &theirs, &mine) {
            prop_assert_eq!(&merge, &kept_over(&base, &theirs, &mine));
            if let Some(applied) = patched(&base, &theirs, &mine) {
                prop_assert_eq!(merge, applied);
            }
        }
    }

    /// Mine is the base with a line put in before line `at`. Where theirs put lines in there too, or changed lines
    /// around it other than one for one, it clashes. Otherwise it lands once, after what theirs made of the lines
    /// before it and before what it made of the rest.
    #[test]
    fn a_line_put_in_lands_on_its_side_of_theirs((base, theirs, _) in three(), at in any::<Index>()) {
        // A missing last ending is its own law's.
        prop_assume!([&base, &theirs].iter().all(|text| text.is_empty() || text.ends_with('\n')));
        let base_lines = lines(&base);
        let at = at.index(base_lines.len() + 1);
        let mine = [&base_lines[..at], &["m\n"], &base_lines[at..]].concat().concat();
        let their_changes = changes(&base_lines, &lines(&theirs), Instant::now() + MOST_DIFFING).changes;
        let clashes = their_changes.iter().any(|change| {
            let around = change.old.start < at && at < change.old.end && change.old.len() != change.new.len();
            around || (change.old.is_empty() && change.old.start == at)
        });
        let landed = || {
            // Lines a change replaced one for one keep their places, so `at` may be among them.
            let last_before = their_changes.iter().rfind(|change| change.old.end <= at);
            let put_at = last_before.map_or(at, |change| change.new.end + at - change.old.end);
            let their_lines = lines(&theirs);
            [&their_lines[..put_at], &["m\n"], &their_lines[put_at..]].concat().concat()
        };

        prop_assert_eq!(merged(&base, &theirs, &mine), (!clashes).then(landed));
    }
}
