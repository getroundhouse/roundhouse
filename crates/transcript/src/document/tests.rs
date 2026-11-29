use gpui_kit::{ListOffset, TestAppContext, px};

use super::Document;
use super::changes::{Change, changed};
use super::tables::{Mark, TableMarks};
use crate::reveal::Wanted;
use crate::selection::Way;
use crate::step_keys::Steps as _;
use crate::texts::{Of, TopBlock};

/// A file the agent changed is read again when its turn ends, and shown again under its name, keeping where it's
/// scrolled to, while another starts at its top.
#[gpui_kit::test]
fn a_text_shown_again_under_its_name_keeps_where_it_s_scrolled_to(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (document, cx) = cx.add_window_view(|_, cx| Document::new(cx));
    let paragraphs = |count: usize| "A paragraph.\n\n".repeat(count);
    let show = |cx: &mut gpui_kit::VisualTestContext, name: &'static str, text: String| {
        document.update(cx, |document, cx| document.show(name.into(), text.into(), cx));
        cx.run_until_parked();
    };
    let scrolled_to = |cx: &mut gpui_kit::VisualTestContext| {
        let top = document.read_with(cx, |document, _| document.list.logical_scroll_top());
        (top.item_ix, top.offset_in_item)
    };
    show(cx, "notes.md", paragraphs(200));
    document.update(cx, |document, _| document.list.scroll_to(ListOffset { item_ix: 120, offset_in_item: px(5.) }));

    show(cx, "notes.md", paragraphs(201));
    assert_eq!(scrolled_to(cx), (120, px(5.)), "read again, it stays where it was");
    show(cx, "other.md", paragraphs(200));
    assert_eq!(scrolled_to(cx), (0, px(0.)), "and another starts at its top");
}

/// A step to a heading takes over from what was being brought into view, such as the end of what's selected that a
/// key moved, which would scroll back to it after.
#[gpui_kit::test]
fn a_step_takes_over_from_what_was_being_brought_into_view(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let (document, cx) = cx.add_window_view(|_, cx| Document::new(cx));
    let text = "# One\n\nA paragraph.\n\n# Two\n\nAnother.";
    document.update(cx, |document, cx| document.show("notes.md".into(), text.into(), cx));
    cx.run_until_parked();
    document.update(cx, |document, _| document.selection.reveal().want(Wanted::End, Of::Document(3)));

    document.update(cx, |document, cx| document.step(Way::On, cx));

    let wanted = document.read_with(cx, |document, _| document.selection.reveal().wants_anything());
    assert!(!wanted, "it isn't brought into view after");
}

/// A changed text shows each block either version has once, in order: one both have as it is, and where they differ,
/// what was removed, then what was added, a table with nothing to be drawn as one with included. A list differs item
/// by item, since one changed item shouldn't mark the rest.
#[test]
fn what_changed_shows_block_by_block_and_a_list_item_by_item() {
    let was = "# Notes\n\nOne.\n\n- x\n- y\n\n1. first\n2. second\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nThe end.\n";
    let is = "# Notes\n\nOne, changed.\n\n- x\n- Y\n- z\n\n1. first\n2. second\n\nNo table.\n\nThe end.\n";

    let shown: Vec<(String, Change)> = changed(was, is)
        .into_iter()
        .map(|(block, change)| (block.source[..block.shown].trim().to_string(), change))
        .collect();

    let expected = [
        ("# Notes", Change::Kept),
        ("One.", Change::Removed),
        ("One, changed.", Change::Added),
        ("- x", Change::Kept),
        ("- y", Change::Removed),
        ("- Y", Change::Added),
        ("- z", Change::Added),
        ("1. first", Change::Kept),
        ("2. second", Change::Kept),
        ("| A | B |\n|---|---|\n| 1 | 2 |", Change::Removed),
        ("No table.", Change::Added),
        ("The end.", Change::Kept),
    ];
    let expected: Vec<(String, Change)> =
        expected.into_iter().map(|(said, change)| (said.to_string(), change)).collect();
    assert_eq!(shown, expected);
}

/// A table's changes, from [`TABLE`] to `is`, as a case of
/// [`a_table_that_changed_is_drawn_once_with_its_rows_and_columns_marked`]: the table the two are drawn as, and its
/// rows, columns and words marked.
struct TableCase {
    what: &'static str,
    is: &'static str,
    written: &'static str,
    rows: Vec<Option<Mark>>,
    columns: Vec<Option<Mark>>,
    words: Vec<&'static str>,
}

/// The table each [`TableCase`] changes.
const TABLE: &str = "| Key | Does |\n|---|---|\n| a | One |\n| b | Opens the `one` above |\n| c | Three |\n";

fn table_cases() -> [TableCase; 6] {
    use Mark::{Added as A, Removed as R};
    [
        TableCase {
            what: "words added to a cell",
            is: "| Key | Does |\n|---|---|\n| a | One |\n| b | Opens the `one` above, or below |\n| c | Three |\n",
            written: "| Key | Does |\n| --- | --- |\n| a | One |\n| b | Opens the `one` above, or below |\n| c | Three |\n",
            rows: vec![None; 4],
            columns: vec![None, None],
            words: vec![", or below"],
        },
        TableCase {
            what: "a word replaced in inline code, put back there",
            is: "| Key | Does |\n|---|---|\n| a | One |\n| b | Opens the `next` above |\n| c | Three |\n",
            written: "| Key | Does |\n| --- | --- |\n| a | One |\n| b | Opens the `one next` above |\n| c | Three |\n",
            rows: vec![None; 4],
            columns: vec![None, None],
            words: vec!["one", "next"],
        },
        TableCase {
            what: "a cell rewritten whole",
            is: "| Key | Does |\n|---|---|\n| a | One |\n| b | Moves |\n| c | Three |\n",
            written: "| Key | Does |\n| --- | --- |\n| a | One |\n| b | Opens the `one` above Moves |\n| c | Three |\n",
            rows: vec![None; 4],
            columns: vec![None, None],
            words: vec!["Opens the one above", "Moves"],
        },
        TableCase {
            what: "a row removed and one added, with no cell in common",
            is: "| Key | Does |\n|---|---|\n| a | One |\n| c | Three |\n| d | Four |\n",
            written: "| Key | Does |\n| --- | --- |\n| a | One |\n| b | Opens the `one` above |\n| c | Three |\n| d | Four |\n",
            rows: vec![None, None, Some(R), None, Some(A)],
            columns: vec![None, None],
            words: vec![],
        },
        TableCase {
            what: "a column removed",
            is: "| Key |\n|---|\n| a |\n| b |\n| c |\n",
            written: "| Key | Does |\n| --- | --- |\n| a | One |\n| b | Opens the `one` above |\n| c | Three |\n",
            rows: vec![None; 4],
            columns: vec![None, Some(R)],
            words: vec![],
        },
        TableCase {
            what: "a column added, and a cell changed in one both have",
            is: "| Key | Does | Since |\n|---|---|:-:|\n| a | One | 1.0 |\n| b | Opens the `next` above | 1.1 |\n| c | Three | 1.2 |\n",
            written: "| Key | Does | Since |\n| --- | --- | :-: |\n| a | One | 1.0 |\n| b | Opens the `one next` above | 1.1 |\n| c | Three | 1.2 |\n",
            rows: vec![None; 4],
            columns: vec![None, None, Some(A)],
            words: vec!["one", "next"],
        },
    ]
}

/// A table both versions have is drawn as one, with a row or a column only one has marked as removed or added, and in
/// a row that changed, the words removed and added in its cells, rather than drawn twice. Rows are compared by how
/// their cells in the columns both have are written, so one written again with other spacing or aligned otherwise
/// changes nothing, and a link that goes elsewhere changes its cell, which is drawn as it was, then as it is, though it
/// shows the same or a word beside it changed. A row removed and one added are one row changed only with a cell in
/// common, so a one-column table's row that changed is removed and added. One whose only column in common is gone is
/// drawn twice, as any other block is. Tables changed in one stretch of a text are drawn as one in order, after the
/// blocks before them, and one that refers to a footnote is too.
#[test]
fn a_table_that_changed_is_drawn_once_with_its_rows_and_columns_marked() {
    let words_of = |block: &TopBlock, marks: &TableMarks| -> Vec<String> {
        let shows = |leaf: u64| block.leaves[usize::try_from(leaf).unwrap()].shows().to_string();
        (marks.words.iter())
            .flat_map(|words| words.ranges.iter().map(move |range| shows(words.leaf)[range.clone()].to_string()))
            .collect()
    };
    for case in table_cases() {
        let blocks = changed(TABLE, case.is);

        let changes: Vec<&Change> = blocks.iter().map(|(_, change)| change).collect();
        let [(block, Change::Table(marks))] = &blocks[..] else { panic!("{}: drawn as {changes:?}", case.what) };
        assert_eq!(block.source[..block.shown].trim_end(), case.written.trim_end(), "{}", case.what);
        assert_eq!((&marks.rows, &marks.columns), (&case.rows, &case.columns), "{}", case.what);
        assert_eq!(words_of(block, marks), case.words, "{}", case.what);
    }

    let linked = |to: &str| format!("| Key | Does |\n|---|---|\n| a | [One]({to}) |\n");
    let moved = changed(&linked("one"), &linked("two"));
    let [(block, Change::Table(marks))] = &moved[..] else { panic!("a link moved isn't a table changed") };
    assert_eq!(block.source[..block.shown].trim_end(), "| Key | Does |\n| --- | --- |\n| a | [One](one) [One](two) |");
    assert_eq!((&marks.rows[..], words_of(block, marks)), (&[None, None][..], vec!["One".into(), "One".into()]));
    let linked_beside = |to: &str, word: &str| format!("| Key | Does |\n|---|---|\n| a | [One]({to}) {word} |\n");
    let moved_beside = changed(&linked_beside("one", "x"), &linked_beside("two", "y"));
    let [(block, Change::Table(marks))] = &moved_beside[..] else { panic!("a link moved beside a word changed") };
    let written = "| Key | Does |\n| --- | --- |\n| a | [One](one) x [One](two) y |";
    assert_eq!(block.source[..block.shown].trim_end(), written, "a link moved beside a word changed");
    assert_eq!(words_of(block, marks), ["One x", "One y"]);
    let noted = |word: &str| format!("| Key | Does |\n|---|---|\n| a | {word} b[^1] |\n\n[^1]: A note.\n");
    let footnoted = changed(&noted("x"), &noted("y"));
    let [(block, Change::Table(marks)), (_, Change::Kept)] = &footnoted[..] else { panic!("referring to a footnote") };
    let written = "| Key | Does |\n| --- | --- |\n| a | x y b[^1] |";
    assert_eq!(block.source[..block.shown].trim_end(), written, "referring to a footnote");
    assert_eq!(words_of(block, marks), ["x", "y"]);
    let bold = |cell: &str| format!("| Key | Does |\n|---|---|\n| k | {cell} |\n");
    let unbolded = changed(&bold("a **b** c"), &bold("a c"));
    let [(block, Change::Table(marks))] = &unbolded[..] else { panic!("a word unbolded isn't a table changed") };
    let written = "| Key | Does |\n| --- | --- |\n| k | a **b** c a c |";
    assert_eq!(block.source[..block.shown].trim_end(), written, "a word whose source runs into markup");
    assert_eq!(words_of(block, marks), ["a b c", "a c"]);
    let one_column = changed("| Key |\n|---|\n| a |\n", "| Key |\n|---|\n| b |\n");
    assert!(
        matches!(&one_column[..], [(_, Change::Table(marks))] if marks.rows == [None, Some(Mark::Removed), Some(Mark::Added)])
    );
    let changes =
        |was: &str, is: &str| -> Vec<Change> { changed(was, is).into_iter().map(|(_, change)| change).collect() };
    let spaced = "|Key|Does|\n|-|-|\n|a|One|\n|b|Opens the `one` above|\n|c|Three|\n";
    assert_eq!(changes(TABLE, spaced), [Change::Kept], "written again with other spacing");
    let aligned = "| Key | Does |\n|:-:|--:|\n| a | One |\n| b | Opens the `one` above |\n| c | Three |\n";
    assert_eq!(changes(TABLE, aligned), [Change::Kept], "aligned otherwise");
    let is = table_cases()[0].is;
    let after_a_paragraph = changes(&format!("A note.\n\n{TABLE}"), &format!("Another.\n\n{is}"));
    assert!(
        matches!(&after_a_paragraph[..], [Change::Removed, Change::Added, Change::Table(_)]),
        "{after_a_paragraph:?}"
    );
    let two = changes(&format!("{TABLE}\n{TABLE}"), &format!("{is}\n{is}"));
    assert!(matches!(&two[..], [Change::Table(_), Change::Table(_)]), "two tables, each changed: {two:?}");
    let other = "| Name |\n|---|\n| a |\n";
    assert_eq!(changes(TABLE, other), [Change::Removed, Change::Added], "with no column in common");
}

mod tables {
    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::super::changes::{Change, changed};
    use super::super::tables::{Mark, TableMarks};
    use crate::texts::{TopBlock, top_blocks};

    /// A table with the column `A`, and some of `B` to `D`, in order, and rows of a few words, some marked up, so what
    /// a cell shows differs from how it's written.
    fn table() -> impl Strategy<Value = String> {
        let columns =
            proptest::sample::subsequence(vec!["B", "C", "D"], 0..=3).prop_map(|more| [vec!["A"], more].concat());
        let cell =
            prop_oneof![Just("x"), Just("x y"), Just("y"), Just("`y`"), Just("**z** x"), Just("a \\| b"), Just("")];
        (columns, vec(vec(cell, 4), 0..5)).prop_map(|(columns, rows)| {
            let line = |cells: Vec<&str>| format!("| {} |\n", cells.join(" | "));
            let mut table = line(columns.clone()) + &line(vec!["---"; columns.len()]);
            for row in rows {
                table += &line(row[..columns.len()].to_vec());
            }
            table
        })
    }

    /// What each body row of `block`, a table, shows in each of the columns `keep` says, row by row, without the
    /// words `marks` marks as `out`, if it's given, with its space between words as one space.
    fn shown(
        block: &TopBlock,
        rows: impl Fn(usize) -> bool,
        keep: impl Fn(usize) -> bool,
        out: Option<(&TableMarks, Mark)>,
    ) -> Vec<Vec<String>> {
        let cells = &block.table.as_ref().expect("a table").rows;
        let shows = |key: Option<u64>| {
            let Some(key) = key else { return String::new() };
            let shows = block.leaves[usize::try_from(key).unwrap()].shows();
            let words =
                (out.iter().flat_map(|(marks, mark)| marks.words.iter().filter(move |words| words.mark == *mark)))
                    .filter(|words| words.leaf == key)
                    .flat_map(|words| words.ranges.iter())
                    .collect::<Vec<_>>();
            let kept: String = shows
                .char_indices()
                .filter(|(at, _)| !words.iter().any(|range| range.contains(at)))
                .map(|(_, c)| c)
                .collect();
            kept.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        (cells.iter().enumerate().skip(1))
            .filter(|(row, _)| rows(*row))
            .map(|(_, row)| {
                (row.iter().enumerate()).filter(|(at, _)| keep(*at)).map(|(_, cell)| shows(cell.key)).collect()
            })
            .collect()
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        /// Two versions of a table with a column in common are drawn as one, which shows each as it was: without the
        /// rows, columns and words added, what's left shows what the table before did, and without those removed,
        /// what the table after does, but for the space between words. Each word marked is within its cell.
        #[test]
        fn a_table_drawn_as_one_shows_each_version_as_it_was(was in table(), is in table()) {
            let blocks = changed(&was, &is);

            let (block, marks) = match &blocks[..] {
                [(_, Change::Kept)] => return Ok(()),
                [(block, Change::Table(marks))] => (block, marks),
                _ => {
                    let changes: Vec<&Change> = blocks.iter().map(|(_, change)| change).collect();
                    return Err(TestCaseError::fail(format!("drawn as {changes:?}")));
                }
            };
            let (before, after) = (&top_blocks(&was)[0], &top_blocks(&is)[0]);
            let not = |mark: Mark| move |at: usize, marks: &[Option<Mark>]| marks[at] != Some(mark);
            let (not_added, not_removed) = (not(Mark::Added), not(Mark::Removed));
            let everything = |_: usize| true;
            let without = |mark| Some((&**marks, mark));
            prop_assert_eq!(
                shown(block, |row| not_added(row, &marks.rows), |at| not_added(at, &marks.columns), without(Mark::Added)),
                shown(before, everything, everything, None)
            );
            prop_assert_eq!(
                shown(block, |row| not_removed(row, &marks.rows), |at| not_removed(at, &marks.columns), without(Mark::Removed)),
                shown(after, everything, everything, None)
            );
            for words in &marks.words {
                let shows = block.leaves[usize::try_from(words.leaf).unwrap()].shows();
                let within = words.ranges.iter().all(|range| shows.get(range.clone()).is_some());
                prop_assert!(within, "{:?} in {shows:?}", words.ranges);
            }
        }
    }
}
