//! What a call did to a file, which one CLI says as hunks and another as the file's text before and after.

use std::time::Duration;

use protocol::event::{FileChange, Hunk, HunkLine, LineMark};
use similar::{ChangeTag, TextDiff};

/// Each event is stored in the log and sent to every client, and a bigger change is too long to read in a transcript
/// anyway. The raw line still has it.
const MAX_LINES: usize = 4000;

/// As git's diff has.
const CONTEXT_LINES: usize = 3;

/// A result waits on it. Past it the comparing is coarser, so a hunk may hold lines both texts have as removed and
/// added.
const MOST_COMPARING: Duration = Duration::from_millis(100);

/// `None` for a change too long to keep.
pub(crate) fn changed(hunks: Vec<Hunk>) -> Option<FileChange> {
    let lines: usize = hunks.iter().map(|hunk| hunk.lines.len()).sum();
    (lines <= MAX_LINES).then_some(FileChange::Changed { hunks })
}

/// The change that makes `new` of `old`, each a file's whole text.
pub(crate) fn between(old: &str, new: &str) -> Option<FileChange> {
    let diff = TextDiff::configure().timeout(MOST_COMPARING).diff_lines(old, new);
    let hunks = diff.grouped_ops(CONTEXT_LINES).into_iter().filter_map(|ops| {
        let first = ops.first()?;
        let start = |at: usize| u32::try_from(at + 1).ok();
        let lines = ops.iter().flat_map(|op| diff.iter_changes(op)).map(|change| {
            let mark = match change.tag() {
                ChangeTag::Equal => LineMark::Same,
                ChangeTag::Delete => LineMark::Removed,
                ChangeTag::Insert => LineMark::Added,
            };
            let text = change.value();
            let text = text.strip_suffix('\n').map_or(text, |text| text.strip_suffix('\r').unwrap_or(text));
            HunkLine { mark, text: text.to_owned() }
        });
        Some(Hunk {
            old_start: start(first.old_range().start)?,
            new_start: start(first.new_range().start)?,
            lines: lines.collect(),
        })
    });
    changed(hunks.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(mark: LineMark, text: &str) -> HunkLine {
        HunkLine { mark, text: text.into() }
    }

    fn numbered(lines: std::ops::RangeInclusive<u32>) -> String {
        lines.fold(String::new(), |text, line| text + &format!("line {line}\n"))
    }

    #[test]
    fn each_place_two_texts_differ_is_a_hunk_at_its_lines_in_both() {
        let old = numbered(1..=20);
        let new = old.replace("line 2\n", "line two\nline 2b\n").replace("line 18\n", "");

        let change = between(&old, &new).unwrap();

        let same = |line: u32| marked(LineMark::Same, &format!("line {line}"));
        let first = vec![
            same(1),
            marked(LineMark::Removed, "line 2"),
            marked(LineMark::Added, "line two"),
            marked(LineMark::Added, "line 2b"),
            same(3),
            same(4),
            same(5),
        ];
        let second = vec![same(15), same(16), same(17), marked(LineMark::Removed, "line 18"), same(19), same(20)];
        let hunks = vec![
            Hunk { old_start: 1, new_start: 1, lines: first },
            Hunk { old_start: 15, new_start: 16, lines: second },
        ];
        assert_eq!(change, FileChange::Changed { hunks });
    }

    #[test]
    fn a_line_is_told_without_its_ending_whichever_it_has() {
        let change = between("a\r\nb\r\n", "a\r\nc").unwrap();

        let lines = vec![marked(LineMark::Same, "a"), marked(LineMark::Removed, "b"), marked(LineMark::Added, "c")];
        assert_eq!(change, FileChange::Changed { hunks: vec![Hunk { old_start: 1, new_start: 1, lines }] });
    }

    #[test]
    fn texts_that_are_the_same_changed_nothing_and_a_huge_change_is_left_out() {
        assert_eq!(between("a\n", "a\n"), Some(FileChange::Changed { hunks: Vec::new() }));
        assert_eq!(between("", &numbered(1..=5000)), None);
        assert!(between(&numbered(1..=5000), &numbered(1..=5001)).is_some(), "what counts is how much changed");
    }
}
