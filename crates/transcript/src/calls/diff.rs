use protocol::event::{Hunk, HunkLine, LineMark};
use similar::{ChangeTag, TextDiff};

use super::lines::{Counts, Mark, NumberedLine, Section};

/// It's worked out where it's drawn, and comparing two long texts that share little takes as long as their lengths
/// multiplied.
const COMPARED_LINES: usize = 1000;

pub fn from_hunks(hunks: &[Hunk]) -> Vec<Section> {
    hunks
        .iter()
        .map(|hunk| {
            let (mut old, mut new) = (hunk.old_start, hunk.new_start);
            let lines = hunk.lines.iter().filter_map(|line| {
                let mark = mark(line.mark)?;
                let number = if mark == Mark::Removed { &mut old } else { &mut new };
                let shown = NumberedLine::new(mark, Some(*number), &line.text);
                *number += 1;
                if mark == Mark::Same {
                    old += 1;
                }
                Some(shown)
            });
            lines.collect()
        })
        .collect()
}

/// Removed lines come before what replaced them, so the words that changed in a run of removed lines can be compared
/// with the run that replaced it.
pub fn from_text(old: &str, new: &str) -> Section {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    if old.len() > COMPARED_LINES || new.len() > COMPARED_LINES {
        let removed = old.iter().map(|text| NumberedLine::new(Mark::Removed, None, text));
        return removed.chain(new.iter().map(|text| NumberedLine::new(Mark::Added, None, text))).collect();
    }
    let diff = TextDiff::from_slices(&old, &new);
    let lines = diff.iter_all_changes().map(|change| {
        let mark = match change.tag() {
            ChangeTag::Equal => Mark::Same,
            ChangeTag::Delete => Mark::Removed,
            ChangeTag::Insert => Mark::Added,
        };
        NumberedLine::new(mark, None, change.value())
    });
    lines.collect()
}

/// Such as one of a patch, which finds its place by what's around it.
pub fn unnumbered(lines: &[HunkLine]) -> Section {
    lines.iter().filter_map(|line| Some(NumberedLine::new(mark(line.mark)?, None, &line.text))).collect()
}

/// How many lines `hunks` add and remove, without copying them.
pub fn change_counts(hunks: &[Hunk]) -> Counts {
    Counts::of(hunks.iter().flat_map(|hunk| &hunk.lines).filter_map(|line| mark(line.mark)))
}

pub fn counts(sections: &[Section]) -> Counts {
    Counts::of(sections.iter().flatten().map(|line| line.mark))
}

/// A mark this build doesn't know is left out, since there's no telling where it goes.
fn mark(mark: LineMark) -> Option<Mark> {
    match mark {
        LineMark::Same => Some(Mark::Same),
        LineMark::Removed => Some(Mark::Removed),
        LineMark::Added => Some(Mark::Added),
        LineMark::Unknown => None,
    }
}

#[cfg(test)]
mod tests {
    use protocol::event::{Hunk, HunkLine, LineMark};

    use super::{Counts, Mark, change_counts, counts, from_hunks, from_text};

    fn line(mark: LineMark, text: &str) -> HunkLine {
        HunkLine { mark, text: text.to_string() }
    }

    #[test]
    fn a_change_counts_the_lines_it_added_and_removed() {
        let lines = |mark, count: usize| Vec::from_fn(count, |n| line(mark, &format!("{mark:?} {n}")));
        let changed = [lines(LineMark::Same, 3), lines(LineMark::Removed, 2), lines(LineMark::Added, 5)].concat();
        let hunks = [Hunk { old_start: 4, new_start: 4, lines: changed }];

        assert_eq!(change_counts(&hunks), Counts { added: 5, removed: 2 }, "from the patch the agent sent back");
        assert_eq!(counts(&from_hunks(&hunks)), Counts { added: 5, removed: 2 });
        let before_it_comes_back = from_text("a\nb\nc", "a\nB\nc\nd");
        assert_eq!(counts(&[before_it_comes_back]), Counts { added: 2, removed: 1 }, "worked out from the edit");
        let only_added = [Hunk { old_start: 1, new_start: 1, lines: lines(LineMark::Added, 4) }];
        assert_eq!(change_counts(&only_added), Counts { added: 4, removed: 0 });
    }

    #[test]
    fn a_long_change_still_shows_only_what_changed() {
        let old = Vec::from_fn(900, |i| format!("line {i}"));
        let mut new = old.clone();
        new[450] = "a new line".to_string();

        let section = from_text(&old.join("\n"), &new.join("\n"));

        assert_eq!(counts(&[section]), Counts { added: 1, removed: 1 });
    }

    #[test]
    fn a_huge_change_shows_as_removed_then_added() {
        let old = "x\n".repeat(1500);

        let section = from_text(&old, "y");

        assert_eq!(section.iter().filter(|line| line.mark == Mark::Removed).count(), 1500);
        assert_eq!(section.last().unwrap().mark, Mark::Added);
    }
}
