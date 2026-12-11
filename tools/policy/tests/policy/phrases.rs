//! A phrase `docs/standards/writing.md` rules out spreads as agents copy the text around it, so every file of ours is
//! checked for each one: docs, comments, strings, identifiers and anchors alike.

use std::path::Path;
use std::process::Command;

/// A phrase to write some other way, as its words: each is one word, `a|b` for any of several, `*'s` for any
/// possessive, such as "hub's", or `.` for no noun next, as at a break, at the end, or before a word in [`NOT_A_NOUN`].
/// Case, an underscore, a hyphen, a line break and a comment's marker between words still match, so a test's name, a
/// heading's anchor and wrapped prose are found too.
struct Avoided {
    words: &'static str,
    /// Words that, just before the phrase, make it another one, such as "on" in "on its own", which means alone.
    not_after: &'static [&'static str],
    instead: &'static str,
    /// Files that name the phrase to rule it out.
    quoted_in: &'static [&'static str],
}

const SAY_WHICH: &str =
    "say whether it's separate, whose it is, or that there's none, as docs/standards/writing.md says";

const NAME_IT: &str = "name what's owned, such as \"the machine's login\", as docs/standards/writing.md says";

/// The rule, and this file, which lists the phrases.
const WRITING: &[&str] = &["docs/standards/writing.md", "tools/policy/tests/policy/phrases.rs"];

const AVOIDED: &[Avoided] = &[
    Avoided { words: "of its|their|your|our|my|his|her own", not_after: &[], instead: SAY_WHICH, quoted_in: WRITING },
    Avoided { words: "of *'s own", not_after: &[], instead: SAY_WHICH, quoted_in: WRITING },
    Avoided { words: "of the|a|an *'s own", not_after: &[], instead: SAY_WHICH, quoted_in: WRITING },
    Avoided {
        words: "its|their|your|our|my|his|her|*'s own .",
        not_after: &["on"],
        instead: NAME_IT,
        quoted_in: WRITING,
    },
];

/// Words that can't start the noun "own" belongs to, so "own" before one of them has lost its noun, as in "keeps the
/// machine's own until it starts".
const NOT_A_NOUN: &[&str] = &[
    "and", "or", "but", "so", "until", "unless", "which", "that", "when", "where", "while", "since", "as", "to", "in",
    "on", "at", "for", "with", "by", "from", "of", "is", "are", "was", "were", "be", "been", "if", "then", "than",
    "it", "they", "there", "here", "this", "these", "those", "has", "have", "had", "not", "nor", "yet", "too", "also",
    "alone", "again", "only", "rather", "instead", "does", "do", "did", "can", "could", "will", "would", "should",
    "may", "might", "must",
];

/// Upstream's code, which keeps upstream's words.
const NOT_OURS: &[&str] = &[
    "third_party/cua/vendor/",
    "third_party/gpui-kit/vendor/",
    "third_party/gpui/",
    "third_party/gpui_platform_apple/",
    "third_party/gpui_platform_ios/",
    "third_party/zed-font-kit/",
];

/// Ends a run of words, so a phrase isn't found across two sentences or two items of a list. Not `!`, which starts a
/// module's doc comment as often as it ends a sentence.
const BREAKS: &[char] = &['.', ',', ';', ':', '?', '(', ')', '[', ']', '{', '}', '|', '='];

#[test]
fn no_file_of_ours_uses_a_phrase_the_writing_standard_rules_out() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut plain_words: Vec<&str> = AVOIDED.iter().map(longest_plain_word).collect();
    plain_words.sort_unstable();
    plain_words.dedup();
    let paths = candidates(&root, &plain_words);
    assert!(paths.len() > 100, "git found only {} files, so this isn't looking in the right place", paths.len());
    let (max_before, max_after) = window_margins();

    let mut found = Vec::new();
    for path in &paths {
        // A file deleted but not yet staged has no text to check.
        let Ok(text) = std::fs::read_to_string(root.join(path)) else { continue };
        let text = if Path::new(path).extension().is_some_and(|extension| extension == "patch") {
            added_lines(&text)
        } else {
            text
        };
        let windows = merged_windows(&text, &plain_words, max_before, max_after);
        let (mut counted_to, mut line_offset) = (0, 0);
        for (start, end) in windows {
            line_offset += memchr::memchr_iter(b'\n', &text.as_bytes()[counted_to..start]).count();
            counted_to = start;
            let words = words(&text[start..end]);
            for avoided in AVOIDED.iter().filter(|avoided| !avoided.quoted_in.contains(&path.as_str())) {
                for line in lines_with(&words, avoided) {
                    found.push(format!("{path}:{}: \"{}\": {}", line + line_offset, avoided.words, avoided.instead));
                }
            }
        }
    }
    assert!(found.is_empty(), "these use a phrase the writing standard rules out:\n{}", found.join("\n"));
}

fn longest_plain_word(avoided: &Avoided) -> &'static str {
    avoided
        .words
        .split(' ')
        .filter(|word| !word.contains(['|', '*', '.']))
        .max_by_key(|word| word.len())
        .expect("a phrase has a plain word")
}

/// How many tokens before and after any phrase's anchor word any `AVOIDED` pattern (including `not_after`) can inspect.
fn window_margins() -> (usize, usize) {
    let (mut before, mut after) = (0, 0);
    for avoided in AVOIDED {
        let pattern: Vec<&str> = avoided.words.split(' ').collect();
        let anchor_word = longest_plain_word(avoided);
        let anchor = pattern.iter().position(|&w| w == anchor_word).unwrap();
        before = before.max(anchor + usize::from(!avoided.not_after.is_empty()));
        after = after.max(pattern.len() - 1 - anchor);
    }
    (before, after)
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '\u{2019}'
}

/// Merged byte ranges around every standalone occurrence of any `plain_words`, expanded by `max_before` words back and
/// `max_after` words forward (stopping at any break character). Tokenizing only these ranges is identical to tokenizing
/// the whole file while skipping the rest of large files.
fn merged_windows(text: &str, plain_words: &[&str], max_before: usize, max_after: usize) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut ranges = Vec::new();
    for &needle in plain_words {
        let target = needle.as_bytes();
        let (lo, hi) = (target[0].to_ascii_lowercase(), target[0].to_ascii_uppercase());
        let mut search = 0;
        while let Some(rel) = memchr::memchr2(lo, hi, &bytes[search..]) {
            let at = search + rel;
            search = at + 1;
            if at + target.len() > bytes.len() || !bytes[at..at + target.len()].eq_ignore_ascii_case(target) {
                continue;
            }
            if text[..at].chars().next_back().is_some_and(is_word_char)
                || text[at + target.len()..].chars().next().is_some_and(is_word_char)
            {
                continue;
            }
            ranges.push((expand_back(text, at, max_before), expand_forward(text, at + target.len(), max_after)));
        }
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged
}

/// Walks backward from `at` across up to `limit` tokens (words or backticks), stopping just after a break character.
fn expand_back(text: &str, at: usize, limit: usize) -> usize {
    let (mut pos, mut tokens, mut in_word) = (at, 0, false);
    for (idx, ch) in text[..at].char_indices().rev() {
        if is_word_char(ch) {
            in_word = true;
            pos = idx;
            continue;
        }
        if in_word {
            tokens += 1;
            in_word = false;
            if tokens > limit {
                return pos;
            }
        }
        if BREAKS.contains(&ch) {
            return idx + ch.len_utf8();
        }
        if ch == '`' {
            tokens += 1;
            if tokens > limit {
                return pos;
            }
        }
        pos = idx;
    }
    0
}

/// Walks forward from `at` across up to `limit` tokens (words or backticks), stopping at a break character.
fn expand_forward(text: &str, at: usize, limit: usize) -> usize {
    let (mut tokens, mut in_word) = (0, false);
    for (rel, ch) in text[at..].char_indices() {
        if is_word_char(ch) {
            in_word = true;
            continue;
        }
        if in_word {
            tokens += 1;
            in_word = false;
            if tokens > limit {
                return at + rel;
            }
        }
        if BREAKS.contains(&ch) {
            return at + rel + ch.len_utf8();
        }
        if ch == '`' {
            tokens += 1;
            if tokens > limit {
                return at + rel;
            }
        }
    }
    text.len()
}

/// The text files of ours that git has, which hold the longest plain word of some phrase, in any case and even inside
/// another word, as in a test's name. Splitting only these into words keeps the test fast.
fn candidates(root: &Path, plain_words: &[&str]) -> Vec<String> {
    let mut git = Command::new("git");
    git.arg("-C").arg(root).args(["grep", "-I", "-l", "-z", "-i", "-F"]);
    for &word in plain_words {
        git.arg("-e").arg(word);
    }
    git.arg("--").args(NOT_OURS.iter().map(|not| format!(":!{not}")));
    let output = git.output().expect("running git");
    // git grep exits with 1 when nothing matches, and 2 on an error.
    assert!(output.status.code().is_some_and(|code| code < 2), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().split('\0').filter(|path| !path.is_empty()).map(String::from).collect()
}

/// A patch of ours to upstream's code, with only the lines it adds, since the others are upstream's. Each other line is
/// left empty, so the lines keep their numbers.
fn added_lines(patch: &str) -> String {
    patch
        .lines()
        .map(|line| if line.starts_with('+') && !line.starts_with("+++") { line } else { "" })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The line each use of `avoided` starts on, counting from 1.
fn lines_with(words: &[Word], avoided: &Avoided) -> Vec<usize> {
    let pattern: Vec<&str> = avoided.words.split(' ').collect();
    let anchor_word = longest_plain_word(avoided);
    let anchor = pattern.iter().position(|&word| word == anchor_word).unwrap();
    (0..words.len())
        .filter(|&start| {
            if words.get(start + anchor).and_then(|w| w.text.as_deref()) != Some(anchor_word) {
                return false;
            }
            let before = start.checked_sub(1).and_then(|at| words[at].text.as_deref());
            !before.is_some_and(|before| avoided.not_after.contains(&before))
                && pattern.iter().enumerate().all(|(at, want)| {
                    let word = words.get(start + at).and_then(|word| word.text.as_deref());
                    if *want == "." {
                        word.is_none_or(|word| NOT_A_NOUN.contains(&word))
                    } else {
                        word.is_some_and(|word| fits(word, want))
                    }
                })
        })
        .map(|start| words[start].line)
        .collect()
}

fn fits(word: &str, want: &str) -> bool {
    want.split('|').any(|choice| {
        // A bare "'s" follows code in backticks, as in "`origin`'s".
        if choice == "*'s" { word.ends_with("'s") || (word.len() > 2 && word.ends_with("s'")) } else { choice == word }
    })
}

/// A word, lowercased, with its line, or `None` for a break between words.
struct Word {
    text: Option<String>,
    line: usize,
}

fn words(text: &str) -> Vec<Word> {
    let mut words = Vec::new();
    let mut current = String::new();
    let (mut line, mut started_on) = (1, 1);
    for character in text.chars() {
        let character = if character == '\u{2019}' { '\'' } else { character };
        if character.is_alphanumeric() || character == '\'' {
            if current.is_empty() {
                started_on = line;
            }
            current.extend(character.to_lowercase());
            continue;
        }
        if !current.is_empty() {
            words.push(Word { text: Some(std::mem::take(&mut current)), line: started_on });
        }
        if BREAKS.contains(&character) {
            words.push(Word { text: None, line });
        }
        // Code in backticks names something, as a noun does.
        if character == '`' {
            words.push(Word { text: Some("`".to_string()), line });
        }
        if character == '\n' {
            line += 1;
        }
    }
    if !current.is_empty() {
        words.push(Word { text: Some(current), line: started_on });
    }
    words
}

fn windowed_lines(text: &str, avoided: &Avoided) -> Vec<usize> {
    let (max_before, max_after) = window_margins();
    let (mut counted_to, mut line_offset) = (0, 0);
    let mut found = Vec::new();
    for (start, end) in merged_windows(text, &[longest_plain_word(avoided)], max_before, max_after) {
        line_offset += memchr::memchr_iter(b'\n', &text.as_bytes()[counted_to..start]).count();
        counted_to = start;
        for line in lines_with(&words(&text[start..end]), avoided) {
            found.push(line + line_offset);
        }
    }
    found
}

#[test]
fn a_phrase_is_found_however_it_is_spelt_and_wrapped() {
    // The phrase is spelt with escaped spaces, underscores and hyphens here, so this file doesn't have the ones it's to
    // find.
    let text = "a turn of\x20its\x20own\nfn a_turn_of\x5fits\x5fown()\n#a-line-of\x2dtheir\x2down\n/// a row of\n/// its\x20own\n\
                of\x20the\x20hub's\x20own, of\x20Roundhouse\u{2019}s\x20own";
    for (avoided, expected) in [(&AVOIDED[0], &[1, 2, 3, 4][..]), (&AVOIDED[1], &[6][..]), (&AVOIDED[2], &[6][..])] {
        assert_eq!(lines_with(&words(text), avoided), expected);
        assert_eq!(windowed_lines(text, avoided), expected);
    }
    let (max_before, max_after) = window_margins();
    assert!(merged_windows("down shown known owner owned fooOwnBar own's", &["own"], max_before, max_after).is_empty());
}

#[test]
fn a_phrase_is_not_found_across_a_break_or_in_a_longer_word() {
    let text = "one of its. Own words, of\x20itself\x20owned, on\x20its\x20own, its\x20own\x20tab";
    for avoided in AVOIDED {
        assert!(lines_with(&words(text), avoided).is_empty(), "{}", avoided.words);
        assert!(windowed_lines(text, avoided).is_empty(), "{}", avoided.words);
    }
}

#[test]
fn own_is_found_where_its_noun_is_dropped() {
    let text = "keeps `origin`'s\x20own, the machine's\x20own until it starts\nwith its\x20own, and\nthe workers'\x20own.\nits\x20own";
    assert_eq!(lines_with(&words(text), &AVOIDED[3]), [1, 1, 2, 3, 4]);
    assert_eq!(windowed_lines(text, &AVOIDED[3]), [1, 1, 2, 3, 4]);
}

#[test]
fn own_with_its_noun_or_meaning_alone_is_not_found() {
    let text = "the machine's\x20own login, its\x20own `.gitignore`, on\x20its\x20own, they own it, its\x20own red dot\n//! each lays out its\x20own\n//! composer";
    assert!(lines_with(&words(text), &AVOIDED[3]).is_empty());
    assert!(windowed_lines(text, &AVOIDED[3]).is_empty());
}
