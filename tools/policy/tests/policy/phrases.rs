//! A phrase `docs/standards/writing.md` rules out spreads as agents copy the text around it, so every file of ours is
//! checked for each one: docs, comments, strings, identifiers and anchors alike.

use std::path::Path;
use std::process::Command;

/// A phrase to write some other way, as its words: each is one word, `a|b` for any of several, or `*'s` for any
/// possessive, such as "hub's". Case, an underscore, a hyphen, a line break and a comment's marker between words still
/// match, so a test's name, a heading's anchor and wrapped prose are found too.
struct Avoided {
    words: &'static str,
    instead: &'static str,
    /// Files that name the phrase to rule it out.
    quoted_in: &'static [&'static str],
}

const SAY_WHICH: &str =
    "say whether it's separate, whose it is, or that there's none, as docs/standards/writing.md says";

const AVOIDED: &[Avoided] = &[
    Avoided {
        words: "of its|their|your|our|my|his|her own",
        instead: SAY_WHICH,
        quoted_in: &["docs/standards/writing.md"],
    },
    Avoided { words: "of *'s own", instead: SAY_WHICH, quoted_in: &["docs/standards/writing.md"] },
    Avoided { words: "of the|a|an *'s own", instead: SAY_WHICH, quoted_in: &["docs/standards/writing.md"] },
];

/// Upstream's code, which keeps upstream's words.
const NOT_OURS: &[&str] = &[
    "third_party/gpui-kit/vendor/",
    "third_party/gpui-pre-apple/",
    "third_party/gpui-pre-ios/",
    "third_party/zed-font-kit/",
];

/// Ends a run of words, so a phrase isn't found across two sentences or two items of a list.
const BREAKS: &[char] = &['.', ',', ';', ':', '!', '?', '(', ')', '[', ']', '{', '}', '|', '='];

#[test]
fn no_file_of_ours_uses_a_phrase_the_writing_standard_rules_out() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let paths = candidates(&root);
    assert!(paths.len() > 100, "git found only {} files, so this isn't looking in the right place", paths.len());

    let mut found = Vec::new();
    for path in &paths {
        // A file deleted but not yet staged has no text to check.
        let Ok(text) = std::fs::read_to_string(root.join(path)) else { continue };
        let text = if Path::new(path).extension().is_some_and(|extension| extension == "patch") {
            added_lines(&text)
        } else {
            text
        };
        let words = words(&text);
        for avoided in AVOIDED.iter().filter(|avoided| !avoided.quoted_in.contains(&path.as_str())) {
            for line in lines_with(&words, avoided.words) {
                found.push(format!("{path}:{line}: \"{}\": {}", avoided.words, avoided.instead));
            }
        }
    }
    assert!(found.is_empty(), "these use a phrase the writing standard rules out:\n{}", found.join("\n"));
}

/// The text files of ours that git has, which hold the longest plain word of some phrase, in any case and even inside
/// another word, as in a test's name. Splitting only these into words keeps the test to about two seconds.
fn candidates(root: &Path) -> Vec<String> {
    let mut git = Command::new("git");
    git.arg("-C").arg(root).args(["grep", "-I", "-l", "-z", "-i", "-F"]);
    for avoided in AVOIDED {
        let plain = avoided.words.split(' ').filter(|word| !word.contains(['|', '*']));
        git.arg("-e").arg(plain.max_by_key(|word| word.len()).expect("a phrase has a plain word"));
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

/// The line each use of `phrase` starts on, counting from 1.
fn lines_with(words: &[Word], phrase: &str) -> Vec<usize> {
    let pattern: Vec<&str> = phrase.split(' ').collect();
    (0..words.len())
        .map(|start| &words[start..])
        .filter(|run| {
            run.len() >= pattern.len()
                && pattern
                    .iter()
                    .zip(*run)
                    .all(|(want, word)| word.text.as_deref().is_some_and(|word| fits(word, want)))
        })
        .map(|run| run[0].line)
        .collect()
}

fn fits(word: &str, want: &str) -> bool {
    if want == "*'s" {
        return word.len() > 2 && word.ends_with("'s");
    }
    want.split('|').any(|choice| choice == word)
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
        if character == '\n' {
            line += 1;
        }
    }
    if !current.is_empty() {
        words.push(Word { text: Some(current), line: started_on });
    }
    words
}

#[test]
fn a_phrase_is_found_however_it_is_spelt_and_wrapped() {
    // The phrase is spelt with escaped spaces, underscores and hyphens here, so this file doesn't have the ones it's to
    // find.
    let text = "a turn of\x20its\x20own\nfn a_turn_of\x5fits\x5fown()\n#a-line-of\x2dtheir\x2down\n/// a row of\n/// its\x20own\n\
                of\x20the\x20hub's\x20own, of\x20Roundhouse\u{2019}s\x20own";
    assert_eq!(lines_with(&words(text), AVOIDED[0].words), [1, 2, 3, 4]);
    assert_eq!(lines_with(&words(text), AVOIDED[1].words), [6]);
    assert_eq!(lines_with(&words(text), AVOIDED[2].words), [6]);
}

#[test]
fn a_phrase_is_not_found_across_a_break_or_in_a_longer_word() {
    let text = "one of its. Own words, of\x20itself\x20owned, on\x20its\x20own, its\x20own\x20tab";
    for avoided in AVOIDED {
        assert!(lines_with(&words(text), avoided.words).is_empty(), "{}", avoided.words);
    }
}
