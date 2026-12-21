use code_view::{At, Between, Change, Gutter, Height, Numbers, Rows, Tint};
use gpui_kit::px;
use protocol::model::{CommentId, DiffSide};

use super::super::layout::{Band, Fold, Row};
use super::super::sides::Sides;
use super::{Format, feed, highest};
use crate::patch::{FilePatch, LineKind, parse};

fn file(patch: &str) -> FilePatch {
    parse(patch).unwrap().remove(0)
}

/// Line 2 of three changed, with a tab kept.
fn changing_line_2() -> Sides {
    Sides::from_patch(&file("--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n a\n-\tb = 1;\n+\tb = 2;\n c\n"), None)
}

fn line(kind: LineKind, old: Option<u32>, new: Option<u32>) -> Row {
    Row::Line { kind, old, new }
}

#[test]
fn one_column_has_each_line_once_with_both_numbers_its_tint_and_where_a_comment_on_it_goes() {
    let rows = [
        line(LineKind::Same, Some(1), Some(1)),
        line(LineKind::Removed, Some(2), None),
        line(LineKind::Added, None, Some(2)),
        Row::Band(Band::Comment(CommentId::from("c"))),
        line(LineKind::Same, Some(3), Some(3)),
        Row::Band(Band::Fold(Fold { old: 4..10, new_start: 4, top: false, end: true, opens: true })),
    ];

    let fed = feed(&rows, &changing_line_2(), Format::Unified, Some((DiffSide::New, 1)), (3, px(40.0)));

    let (lines, at) = &fed.columns[0];
    assert_eq!(lines.text(), "a\n\tb = 1;\n\tb = 2;\nc", "one line each, with its tab, and no ending after the last");
    let beside = lines.feed();
    let tints = [(0, Tint::Marked), (1, Tint::Changed(Change::Removed)), (2, Tint::Changed(Change::Added))];
    assert_eq!(beside.tints, tints, "the line a comment is being written on is marked");
    let text = lines.text();
    let words: Vec<(&str, Change)> =
        beside.words.iter().map(|(range, change)| (&text[range.clone()], *change)).collect();
    assert_eq!(words, [("1", Change::Removed), ("2", Change::Added)], "by the bytes of the text, tab and all");
    let (comment, fold) = (beside.between[0].rows, beside.between[1].rows);
    assert_eq!((beside.between[0].at, beside.between[1].at), (At::Below(2), At::Below(3)));
    assert!(matches!(comment, Rows::Drawn { height: Height::Content, .. }), "as tall as the comment: {comment:?}");
    assert!(matches!(fold, Rows::Drawn { height: Height::Lines(1), .. }), "one line tall: {fold:?}");
    assert_eq!(fed.bands.len(), 2);
    let ats = [Some((DiffSide::New, 1)), Some((DiffSide::Old, 2)), Some((DiffSide::New, 2)), Some((DiffSide::New, 3))];
    assert_eq!(at.iter().map(|line| line.at()).collect::<Vec<_>>(), ats);
}

#[test]
fn compact_shows_one_number_per_line_and_keeps_edit_positions_as_folds_open() {
    let file = file("--- a/f\n+++ b/f\n@@ -1 +1 @@\n-a\n+A\n@@ -4 +4 @@\n-d\n+D\n");
    let sides = Sides::with_base(&file, "a\nb\nc\nd\n", None);
    let rows = [
        line(LineKind::Removed, Some(1), None),
        line(LineKind::Added, None, Some(1)),
        Row::Band(Band::Fold(Fold { old: 2..4, new_start: 2, top: false, end: false, opens: true })),
        line(LineKind::Removed, Some(4), None),
        line(LineKind::Added, None, Some(4)),
    ];
    let fed = feed(&rows, &sides, Format::Compact, None, (4, px(0.0)));
    let beside = fed.columns[0].0.feed();
    let signs = [Some(Change::Removed), Some(Change::Added)];
    let numbers = vec![vec![Some(1), Some(1), Some(4), Some(4)]];
    assert_eq!(beside.numbers, Numbers::Given(Gutter::new(numbers, signs.repeat(2), 4, px(0.0))));
    assert!(matches!(beside.between[0].rows, Rows::Drawn { height: Height::Lines(2), .. }));
    assert_eq!(fed.edit_rows(&file), [0, 2]);
    let mut opened = rows.to_vec();
    opened.splice(2..3, [line(LineKind::Same, Some(2), Some(2)), line(LineKind::Same, Some(3), Some(3))]);
    assert_eq!(feed(&opened, &sides, Format::Compact, None, (4, px(0.0))).edit_rows(&file), [0, 4]);
}

#[test]
fn side_by_side_a_side_with_no_line_beside_the_other_s_has_filler_rows_and_shares_the_rows_between() {
    let rows = [
        Row::Pair { old: Some(1), new: Some(1), same: true },
        Row::Pair { old: Some(2), new: Some(2), same: false },
        Row::Pair { old: None, new: Some(3), same: false },
        Row::Band(Band::Draft),
    ];
    let sides = Sides::from_patch(&file("--- a/f\n+++ b/f\n@@ -1,2 +1,3 @@\n a\n-b\n+B\n+C\n"), None);

    let fed = feed(&rows, &sides, Format::Split, None, (3, px(40.0)));

    let [(old, old_at), (new, _)] = &fed.columns[..] else { panic!("two columns") };
    assert_eq!((old.text().as_ref(), new.text().as_ref()), ("a\nb", "a\nB\nC"));
    let filler = Between { at: At::Below(1), rows: Rows::Filler(1) };
    assert_eq!(old.feed().between[0], filler, "beside line 3, which only the new side has");
    assert_eq!(old.feed().between[1].rows, new.feed().between[0].rows, "the draft across both");
    assert_eq!(old_at[0].at(), Some((DiffSide::New, 1)), "a comment on a line both have goes on the new side's");
}

#[test]
fn a_side_with_no_lines_stands_its_one_empty_line_in_for_the_first_filler_row() {
    let rows = [
        Row::Pair { old: None, new: Some(1), same: false },
        Row::Pair { old: None, new: Some(2), same: false },
        Row::Pair { old: None, new: Some(3), same: false },
    ];
    let sides = Sides::from_patch(&file("--- /dev/null\n+++ b/f\n@@ -0,0 +1,3 @@\n+a\n+b\n+c\n"), None);

    let fed = feed(&rows, &sides, Format::Split, None, (3, px(40.0)));

    let (old, at) = &fed.columns[0];
    assert_eq!(old.text(), "");
    assert_eq!(old.feed().tints, [(0, Tint::Filler)]);
    assert_eq!(old.feed().between, [Between { at: At::Below(0), rows: Rows::Filler(2) }], "with the rest below it");
    assert_eq!(at.iter().map(|line| line.at()).collect::<Vec<_>>(), [None]);
}

fn digits(numbers: &Numbers) -> usize {
    match numbers {
        Numbers::Given(gutter) => gutter.digits(),
        Numbers::Own => 0,
    }
}

/// Both sides number their lines in lanes as wide as the file's highest line, whichever lines show, so opening lines
/// doesn't widen them and the sides' lanes match.
#[test]
fn both_sides_numbers_are_as_wide_as_the_file_s_highest_line() {
    let rows =
        [Row::Pair { old: Some(1), new: Some(1), same: true }, Row::Pair { old: Some(2), new: Some(2), same: false }];

    let fed = feed(&rows, &changing_line_2(), Format::Split, None, (1_200, px(40.0)));

    let widths: Vec<usize> = fed.columns.iter().map(|(lines, _)| digits(&lines.feed().numbers)).collect();
    assert_eq!(widths, [4, 4]);
}

/// A line is keyed by its old number where it has one, so the same line has the same key in one column and side by
/// side, and as the diff is read again with lines added above it, and by its new number where it hasn't.
#[test]
fn a_line_is_keyed_by_its_old_number_where_it_has_one() {
    let one = [
        line(LineKind::Same, Some(1), Some(1)),
        line(LineKind::Removed, Some(2), None),
        line(LineKind::Added, None, Some(2)),
    ];
    let pairs =
        [Row::Pair { old: Some(1), new: Some(1), same: true }, Row::Pair { old: Some(2), new: Some(2), same: false }];

    let column = feed(&one, &changing_line_2(), Format::Unified, None, (3, px(40.0)));
    let sides = feed(&pairs, &changing_line_2(), Format::Split, None, (3, px(40.0)));

    let keys = |fed: &super::Fed, ix: usize| fed.columns[ix].0.feed().keys.clone();
    let (same, removed, added) = (keys(&column, 0)[0], keys(&column, 0)[1], keys(&column, 0)[2]);
    assert_eq!(keys(&sides, 0), [same, removed], "the old side's");
    assert_eq!(keys(&sides, 1), [same, added], "the new side's");
    assert!(added != removed && added != same);
}

/// The last of the lines the file had, after the last change, on the side the change made longer.
#[test]
fn the_highest_line_is_the_file_s_last_on_its_longer_side() {
    let adding = file("--- a/f\n+++ b/f\n@@ -2,2 +2,3 @@\n b\n+x\n c\n");

    assert_eq!(highest(&adding, Some(9_999)), 10_000, "a line added above the 9,997 after the change");
    assert_eq!(highest(&adding, None), 4, "the last the change reaches, before the file's length is known");
    let added = file("--- /dev/null\n+++ b/f\n@@ -0,0 +1,2 @@\n+a\n+b\n");
    assert_eq!(highest(&added, Some(0)), 2, "a file the branch adds");
}
