//! A sentence with room left takes one more clause every time something is added to it, so
//! `docs/standards/writing.md` gives every sentence in a doc a limit.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// A longer sentence hangs more onto its main clause than a reader holds at once.
const MAX_SENTENCE_WORDS: usize = 40;

/// As (path, how many sentences over [`MAX_SENTENCE_WORDS`] it has). The number only comes down.
const LONG_SENTENCES: &[(&str, usize)] = &[
    ("README.md", 1),
    ("docs/decisions/hubs-use-roundhouse-relays.md", 1),
    ("docs/decisions/interaction-mode.md", 3),
    ("docs/decisions/screens-in-lfs.md", 1),
    ("docs/decisions/silence-never-ends-a-worker.md", 2),
    ("docs/decisions/spoken-prompt-carries-instruction.md", 1),
    ("docs/decisions/transcript-keeps-its-texts.md", 1),
    ("docs/decisions/worker-holds-the-only-terminal.md", 2),
    ("docs/guide/concepts/the-hub.md", 1),
    ("docs/guide/concepts/who-agents-are-on-github.md", 8),
    ("docs/guide/get-started/install.md", 1),
    ("docs/guide/guides/archive-and-restore.md", 1),
    ("docs/guide/guides/dictate-a-prompt.md", 1),
    ("docs/guide/guides/talk-with-the-agent.md", 1),
    ("docs/guide/guides/watch-context-and-limits.md", 1),
    ("docs/guide/help/troubleshooting.md", 4),
    ("docs/guide/reference/chats/context-compacting-and-the-cache.md", 1),
    ("docs/guide/reference/chats/questions-and-approvals.md", 2),
    ("docs/guide/reference/chats/what-a-chat-shows.md", 6),
    ("docs/guide/reference/command-line.md", 2),
    ("docs/guide/reference/keys.md", 1),
    ("docs/guide/reference/pull-request-states.md", 1),
    ("docs/guide/reference/settings.md", 8),
    ("docs/guide/reference/where-data-is-kept.md", 3),
    ("docs/principles/agents.md", 1),
    ("docs/principles/events.md", 1),
    ("docs/principles/failure.md", 4),
    ("docs/principles/keeping-observations.md", 1),
    ("docs/principles/layers.md", 1),
    ("docs/principles/observability.md", 1),
    ("docs/principles/observations.md", 1),
    ("docs/principles/outside-systems.md", 2),
    ("docs/principles/parts.md", 1),
    ("docs/principles/records.md", 2),
    ("docs/principles/serving.md", 2),
    ("docs/principles/state.md", 1),
    ("docs/principles/versions.md", 2),
    ("docs/reference/antigravity-cli.md", 17),
    ("docs/reference/brilliant.md", 13),
    ("docs/reference/claude-cli.md", 3),
    ("docs/reference/codex-cli.md", 3),
    ("docs/reference/commands.md", 2),
    ("docs/reference/conformance.md", 4),
    ("docs/reference/file-watching.md", 2),
    ("docs/reference/github.md", 3),
    ("docs/reference/inspiration.md", 1),
    ("docs/reference/layout.md", 2),
    ("docs/reference/microsandbox.md", 1),
    ("docs/reference/performance.md", 11),
    ("docs/spec/README.md", 2),
    ("docs/spec/chats.md", 155),
    ("docs/spec/components.md", 63),
    ("docs/spec/diff.md", 17),
    ("docs/spec/files.md", 13),
    ("docs/spec/home.md", 3),
    ("docs/spec/hubs.md", 4),
    ("docs/spec/look.md", 40),
    ("docs/spec/menus.md", 17),
    ("docs/spec/mobile.md", 23),
    ("docs/spec/proposals.md", 24),
    ("docs/spec/settings.md", 72),
    ("docs/spec/sidebar.md", 15),
    ("docs/spec/updates.md", 17),
    ("docs/spec/window.md", 9),
    ("docs/spec/workspaces.md", 47),
    ("docs/standards/components.md", 10),
    ("docs/standards/gpui.md", 23),
    ("docs/standards/issues.md", 4),
    ("docs/standards/manual-checks.md", 15),
    ("docs/standards/merging.md", 4),
    ("docs/standards/platforms.md", 3),
    ("docs/standards/pull-requests.md", 3),
    ("docs/standards/reviews.md", 9),
    ("docs/standards/rust.md", 4),
    ("docs/standards/stacks.md", 5),
    ("docs/standards/test-levels.md", 1),
    ("docs/standards/testing.md", 2),
    ("docs/standards/who-decides.md", 1),
    ("docs/standards/workarounds.md", 1),
];

#[test]
fn every_sentence_in_a_doc_stays_within_its_word_limit() {
    let long: BTreeMap<String, Vec<usize>> = docs()
        .into_iter()
        .map(|(path, text)| (path, long_sentences(&text)))
        .filter(|(_, lines)| !lines.is_empty())
        .collect();

    let more: Vec<_> = long
        .iter()
        .filter(|(path, lines)| {
            LONG_SENTENCES.iter().find(|(listed, _)| listed == path).is_none_or(|(_, allowed)| lines.len() > *allowed)
        })
        .map(|(path, lines)| format!("{path}: {} long, on lines {lines:?}", lines.len()))
        .collect();
    assert!(
        more.is_empty(),
        "a sentence over {MAX_SENTENCE_WORDS} words hangs too much on one clause, so split it, as \
         `docs/standards/writing.md` says:\n{}",
        more.join("\n")
    );

    let stale: Vec<_> = LONG_SENTENCES
        .iter()
        .filter(|(path, allowed)| long.get(*path).map_or(0, Vec::len) < *allowed)
        .map(|(path, _)| format!("(\"{path}\", {}),", long.get(*path).map_or(0, Vec::len)))
        .collect();
    assert!(stale.is_empty(), "fewer long sentences now, so lower these in `LONG_SENTENCES`:\n{}", stale.join("\n"));
}

/// Every Markdown file of ours that git has under `docs/`, and the two at the root that are read most.
fn docs() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z", "--", "docs/*.md", "AGENTS.md", "README.md"])
        .output()
        .expect("running git");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let paths = String::from_utf8(output.stdout).unwrap();
    let docs: Vec<_> = paths
        .split('\0')
        .filter(|path| !path.is_empty())
        .filter_map(|path| std::fs::read_to_string(root.join(path)).ok().map(|text| (path.to_string(), text)))
        .collect();
    assert!(docs.len() > 100, "git listed only {} docs, so this isn't looking in the right place", docs.len());
    docs
}

/// The line each sentence over [`MAX_SENTENCE_WORDS`] starts on, counting from 1.
fn long_sentences(text: &str) -> Vec<usize> {
    prose(text)
        .into_iter()
        .flat_map(|(line, paragraph)| sentences(&paragraph).into_iter().map(move |words| (line, words)))
        .filter(|(_, words)| *words > MAX_SENTENCE_WORDS)
        .map(|(line, _)| line)
        .collect()
}

/// Each paragraph or list item, with the line it starts on. Code blocks, tables, headings and pictures aren't prose.
fn prose(text: &str) -> Vec<(usize, String)> {
    let mut paragraphs = Vec::new();
    let mut current: Option<(usize, String)> = None;
    let mut in_code = false;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            paragraphs.extend(current.take());
            continue;
        }
        let item = list_item(trimmed);
        if in_code || trimmed.is_empty() || trimmed.starts_with(['|', '#', '<']) || trimmed.starts_with("![") {
            paragraphs.extend(current.take());
            continue;
        }
        if item.is_some() {
            paragraphs.extend(current.take());
        }
        let words = item.unwrap_or(trimmed);
        match &mut current {
            Some((_, paragraph)) => {
                paragraph.push(' ');
                paragraph.push_str(words);
            }
            None => current = Some((index + 1, words.to_string())),
        }
    }
    paragraphs.extend(current);
    paragraphs
}

/// What follows a list item's marker, `- `, `* ` or `1. `.
fn list_item(line: &str) -> Option<&str> {
    if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
        return Some(rest);
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    (digits > 0).then(|| line[digits..].strip_prefix(". ")).flatten()
}

/// How many words each sentence has. Code in backticks is one word, however many it holds, and a full stop inside it
/// ends nothing unless it's the code's last character. A sentence ends at `.`, `!` or `?`, after any closing quote,
/// bracket or bold, before a space and then a letter, a number, code, a link or the end.
fn sentences(paragraph: &str) -> Vec<usize> {
    let mut counts = Vec::new();
    let (mut words, mut in_word, mut in_code) = (0, false, false);
    let characters: Vec<char> = paragraph.chars().collect();
    let stop = |at: usize| characters.get(at).is_some_and(|stop| matches!(stop, '.' | '!' | '?'));
    for (at, character) in characters.iter().enumerate() {
        if *character == '`' {
            in_code = !in_code;
        }
        if character.is_whitespace() && !in_code {
            in_word = false;
            continue;
        }
        if !in_word {
            words += 1;
            in_word = true;
        }
        let closes_code_on_a_stop = *character == '`' && !in_code && at > 0 && stop(at - 1);
        if in_code || !(stop(at) || closes_code_on_a_stop) {
            continue;
        }
        let mut after = characters[at + 1..].iter().skip_while(|next| matches!(next, '"' | '\'' | ')' | ']' | '*'));
        let ends = match after.next() {
            None => true,
            Some(space) if space.is_whitespace() => after
                .find(|next| !next.is_whitespace())
                .is_none_or(|next| next.is_alphanumeric() || matches!(next, '*' | '`' | '"' | '[')),
            Some(_) => false,
        };
        if ends {
            counts.push(words);
            words = 0;
        }
    }
    if words > 0 {
        counts.push(words);
    }
    counts
}

#[test]
fn a_sentence_ends_at_its_full_stop_and_not_inside_code_or_a_number() {
    assert_eq!(sentences("One two. Three four five! Six?"), [2, 3, 1]);
    assert_eq!(sentences("Read `a. b. c` here, at 0.3 s. Then **stop.** Done"), [6, 2, 1]);
    assert_eq!(sentences("It says \"go.\" Then it goes."), [3, 3]);
    assert_eq!(sentences("It thickens. macOS thins. See `a.md`, or 3.5."), [2, 2, 4]);
    assert_eq!(sentences("It says `Done.` Then it stops."), [3, 3]);
}

#[test]
fn prose_leaves_out_code_tables_headings_and_pictures_and_splits_list_items() {
    let text = "# Title\n\nOne line\nand its next.\n\n```\ncode here.\n```\n| a | b |\n- An item.\n- Another\n  wrapped.\n![A picture](x.png)\n1. Numbered.";
    assert_eq!(
        prose(text),
        [
            (3, "One line and its next.".to_string()),
            (10, "An item.".to_string()),
            (11, "Another wrapped.".to_string()),
            (14, "Numbered.".to_string()),
        ]
    );
}
