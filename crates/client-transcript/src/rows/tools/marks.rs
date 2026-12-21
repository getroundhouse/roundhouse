//! The words that changed in a diff's lines, worked out once for each diff and kept, since a call's lines are drawn on
//! every frame while it's open, and comparing them takes far longer than drawing them.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;

use ::transcript::calls::lines::{Mark, NumberedLine, Section};

const KEPT: usize = 128;

thread_local! {
    /// By a hash of the lines, which are compared too, since two diffs can share a hash.
    static KEPT_MARKS: RefCell<HashMap<u64, Rc<Vec<Section>>>> = RefCell::new(HashMap::new());
}

/// Sections with nothing to compare, as a new file has, are given back as they are.
pub(super) fn marked(sections: &Rc<Vec<Section>>) -> Rc<Vec<Section>> {
    let replaced = |section: &Section| {
        let has = |mark| section.iter().any(|line| line.mark == mark);
        has(Mark::Removed) && has(Mark::Added)
    };
    if !sections.iter().any(replaced) {
        return sections.clone();
    }
    let mut hasher = DefaultHasher::new();
    sections.hash(&mut hasher);
    let key = hasher.finish();
    KEPT_MARKS.with_borrow_mut(|kept| {
        if let Some(found) = kept.get(&key).filter(|found| same_lines(found, sections)) {
            return found.clone();
        }
        let marked: Rc<Vec<Section>> = Rc::new(sections.iter().cloned().map(mark_changes).collect());
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, marked.clone());
        marked
    })
}

fn same_lines(marked: &[Section], sections: &[Section]) -> bool {
    marked.len() == sections.len()
        && marked.iter().zip(sections).all(|(a, b)| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)))
}

fn same(a: &NumberedLine, b: &NumberedLine) -> bool {
    (a.mark, a.number, &a.text) == (b.mark, b.number, &b.text)
}

fn mark_changes(mut section: Section) -> Section {
    let lines: Vec<(look::LineChange, &str)> = (section.iter())
        .map(|line| {
            let change = match line.mark {
                Mark::Same => look::LineChange::Same,
                Mark::Removed => look::LineChange::Removed,
                Mark::Added => look::LineChange::Added,
            };
            (change, line.text.as_str())
        })
        .collect();
    let marks = look::word_changes(&lines);
    for (line, changed) in section.iter_mut().zip(marks) {
        line.changed = changed;
    }
    section
}

#[cfg(test)]
mod tests {
    use ::transcript::calls::diff::{counts, from_hunks, from_text};
    use ::transcript::calls::lines::Counts;
    use protocol::event::{Hunk, HunkLine, LineMark};

    use super::*;

    fn marked_on_added(sections: &[Section]) -> Vec<&str> {
        let line = &sections[0][1];
        line.changed.iter().map(|range| &line.text[range.clone()]).collect()
    }

    #[test]
    fn a_diff_s_marks_are_worked_out_once_and_kept() {
        let sections = Rc::new(vec![from_text("let a = 1;", "let a = 2;")]);

        let (first, again) = (marked(&sections), marked(&Rc::new(sections.to_vec())));

        assert!(Rc::ptr_eq(&first, &again), "the same lines get what was kept");
        assert_eq!(marked_on_added(&first), ["2"]);
        let other = marked(&Rc::new(vec![from_text("let a = 1;", "let b = 1;")]));
        assert_eq!(marked_on_added(&other), ["b"], "other lines get their own marks");
    }

    #[test]
    fn sections_with_nothing_to_compare_are_given_back_as_they_are() {
        let sections = Rc::new(vec![from_text("", "new\nlines")]);

        assert!(Rc::ptr_eq(&marked(&sections), &sections));
    }
    #[test]
    fn the_words_that_changed_are_marked_in_runs_of_any_length() {
        let section = mark_changes(from_text("# one two\n# three", "# one three"));

        let marked =
            |line: &NumberedLine| line.changed.iter().map(|range| line.text[range.clone()].to_string()).collect();
        let marks: Vec<Vec<String>> = section.iter().map(marked).collect();
        assert_eq!(marks, [vec!["two".to_string()], vec![], vec![]], "`three` only moved");
    }
    #[test]
    fn a_patch_s_lines_are_numbered_as_in_the_file() {
        let line = |mark, text: &str| HunkLine { mark, text: text.to_owned() };
        let hunks = [Hunk {
            old_start: 29,
            new_start: 30,
            lines: vec![
                line(LineMark::Same, "Self::Clear => \"clear\","),
                line(LineMark::Removed, "Self::Caution => \"caution\","),
                line(LineMark::Added, "Self::Caution => \"approach with caution\","),
                line(LineMark::Unknown, "a line this build can't place"),
                line(LineMark::Same, "Self::Stop => \"stop\","),
            ],
        }];

        let sections = from_hunks(&hunks);
        let marked = mark_changes(sections[0].clone());

        let numbers: Vec<_> = sections[0].iter().map(|line| (line.mark, line.number)).collect();
        assert_eq!(
            numbers,
            [(Mark::Same, Some(30)), (Mark::Removed, Some(30)), (Mark::Added, Some(31)), (Mark::Same, Some(32))]
        );
        let added = &marked[2];
        assert_eq!(added.changed.iter().map(|range| &added.text[range.clone()]).collect::<Vec<_>>(), ["approach with"]);
        assert!(marked[1].changed.is_empty(), "nothing was taken out of the old line");
        assert_eq!(counts(&sections), Counts { added: 1, removed: 1 });
    }

    #[test]
    fn a_change_worked_out_from_text_keeps_what_both_sides_share() {
        let section = from_text("a\nb\nc\nd", "a\nB\nc\nnew\nd");

        let marks: Vec<_> = section.iter().map(|line| (line.mark, line.text.as_str())).collect();
        assert_eq!(
            marks,
            [
                (Mark::Same, "a"),
                (Mark::Removed, "b"),
                (Mark::Added, "B"),
                (Mark::Same, "c"),
                (Mark::Added, "new"),
                (Mark::Same, "d"),
            ]
        );
        assert!(section.iter().all(|line| line.number.is_none()), "the file's numbers aren't known");
        assert!(mark_changes(section)[1].changed.is_empty(), "lines with nothing in common changed whole");
    }
}
