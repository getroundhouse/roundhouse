use std::ops::Range;

use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

fn needle(query: &str) -> Needle {
    Needle::new(query).unwrap()
}

fn found<'a>(query: &str, text: &'a str) -> Vec<&'a str> {
    needle(query).ranges(text).map(|range| &text[range]).collect()
}

#[test]
fn case_is_ignored_and_matches_dont_overlap() {
    assert_eq!(found("fix", "Fix the FIX, then fix it"), ["Fix", "FIX", "fix"]);
    assert_eq!(found("aa", "aaaa a"), ["aa", "aa"], "each looked for after the last");
    assert_eq!(found("é", "CAFÉ café"), ["É", "é"]);
    assert!(found("x", "nothing here").is_empty());
}

#[test]
fn a_character_whose_lower_case_is_two_matches_only_both() {
    // `İ` is `i` and a combining dot in lower case.
    assert_eq!(found("i\u{307}", "İ"), ["İ"]);
    assert!(found("i", "İ").is_empty(), "a match never stops partway through a character");
}

#[test]
fn a_needle_is_something_to_look_for_and_not_too_much() {
    assert_eq!(Needle::new(""), Err(NeedleError::Empty));
    assert!(Needle::new(" ").is_ok(), "a space is something to look for");
    assert!(Needle::new(&"x".repeat(Needle::MOST_CHARS)).is_ok());
    assert_eq!(Needle::new(&"é".repeat(Needle::MOST_CHARS + 1)), Err(NeedleError::TooLong), "counted in characters");
}

/// Text that has what matching gets wrong: letters of either case, ones whose lower case is longer or not ASCII, what
/// Markdown marks text with, and what's around them.
fn text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        "[aAbB ]{0,6}",
        "[*_`~\\\\]{1,2}",
        "[\n\t \"\\\\:,{}]{1,2}",
        Just("é".to_string()),
        Just("É".to_string()),
        Just("İ".to_string()),
        Just("ß".to_string()),
        Just("\u{212A}".to_string()),
        "\\PC{0,3}",
    ];
    proptest::collection::vec(piece, 0..10).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn matches_are_the_needle_ignoring_case_and_none_is_missed(text in text(), query in text()) {
        let Ok(needle) = Needle::new(&query) else { return Ok(()) };
        let lower = |text: &str| text.chars().flat_map(char::to_lowercase).collect::<String>();
        let ranges: Vec<Range<usize>> = needle.ranges(&text).collect();

        let mut from = 0;
        for range in &ranges {
            prop_assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
            prop_assert!(range.start >= from, "{ranges:?} overlap");
            prop_assert_eq!(lower(&text[range.clone()]), lower(&query));
            let skipped = &text[from..range.start];
            prop_assert!(skipped.char_indices().all(|(at, _)| needle.matches_at(&text[from + at..]).is_none()));
            from = range.end;
        }
        prop_assert!(text[from..].char_indices().all(|(at, _)| needle.matches_at(&text[from + at..]).is_none()));
    }

    #[test]
    fn plain_text_is_scanned_by_its_rarest_byte_to_the_same_matches(
        text in "[aAeEzZ0 .]{0,40}",
        query in "[aAeEzZ0 .]{1,4}",
    ) {
        let needle = needle(&query);
        let (text, query) = (text.as_bytes(), query.as_bytes());
        let mut expected = Vec::new();
        let mut from = 0;
        while let Some(at) = (from..text.len()).find(|&at| {
            text.get(at..at + query.len()).is_some_and(|part| part.eq_ignore_ascii_case(query))
        }) {
            expected.push(at..at + query.len());
            from = at + query.len();
        }

        let text = std::str::from_utf8(text).unwrap();
        prop_assert_eq!(needle.ranges(text).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn ascii_is_found_as_any_text_is(text in "[aAbB -]{0,24}", query in "[aAbB -]{1,4}") {
        let needle = Needle::new(&query).unwrap();
        let quick: Vec<Range<usize>> = needle.ranges(&text).collect();
        let mut slow = Vec::new();
        let mut from = 0;
        while let Some(found) = needle.next(&text, from) {
            from = found.end;
            slow.push(found);
        }

        prop_assert_eq!(quick, slow);
    }
}
