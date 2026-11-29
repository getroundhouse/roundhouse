//! What changed in a table, row by row and column by column, so a changed cell doesn't mark the whole table. The two
//! versions are drawn as one table, with every column either has, matched by what its header says, and every row
//! either has, in order: one in both as it is, and one only the version before or after has where it has it. A row
//! that changed, one removed and one added in its place that have a cell in common, is one row, with each of its
//! cells that changed written as `cells` says: the words removed struck through, before the words added. A row or a
//! column only one version has is marked whole, as removed or added. Columns are matched by how their headers are
//! written, and rows by how their cells in the columns both have are, each trimmed, so a table written again with
//! other spacing marks nothing, and a column's being removed doesn't mark every row. A change to a column's
//! alignment alone isn't marked, since nothing would show it.

use std::ops::Range;
use std::sync::Arc;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use gpui_kit::base::text::editor_host::ColumnAlign;

use super::cells::{Cell, Merged, Placed};
use crate::texts::{Leaf, TableCell, TopBlock, top_blocks};

/// How a row, a column or words of a table changed, if they did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mark {
    /// Only the version before has it.
    Removed,
    /// Only the version after has it.
    Added,
}

/// What changed in a table, by where it is in the table the two versions are drawn as.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct TableMarks {
    /// How each row changed, header first, which never does.
    pub(super) rows: Vec<Option<Mark>>,
    /// How each column changed.
    pub(super) columns: Vec<Option<Mark>>,
    /// The words removed and the words added in each cell of a row that changed.
    pub(super) words: Vec<Words>,
}

/// Words of a cell marked as removed or added: the leaf the cell's drawn as, and where they are in what it shows.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Words {
    pub(super) leaf: u64,
    pub(super) ranges: Vec<Range<usize>>,
    pub(super) mark: Mark,
}

impl TableMarks {
    /// Whether they mark nothing, as for a table written again with other spacing.
    pub(super) fn change_nothing(&self) -> bool {
        self.rows.iter().chain(&self.columns).all(Option::is_none) && self.words.is_empty()
    }
}

/// `was` and `is` as one table, with what changed in it, if both are tables that have a column in common. Its flow is
/// `is`'s, where it stands among the blocks of the text. A cell that changed is written word by word where it can
/// be, and whole where the kit doesn't read it back as it was meant, and the table is drawn as each was if one still
/// isn't.
pub(super) fn compared(was: &TopBlock, is: &TopBlock) -> Option<(TopBlock, Arc<TableMarks>)> {
    let (old, new) = (Grid::of(was)?, Grid::of(is)?);
    let columns = matched_columns(&old, &new)?;
    let rows = matched_rows(&old, &new, &columns);
    let mut edits = edits(&old, &new, &columns, &rows);
    for whole in [false, true] {
        let (written, at) = written(&old, &new, &columns, &rows, &edits);
        // Read as anything but the one table, it's as if no cell were.
        let table = read(&written, was, is);
        let shown = (edits.iter().zip(&at)).map(|(edit, at)| table.as_ref().and_then(|table| edit.shown(table, *at)));
        let shown = shown.collect::<Vec<_>>();
        if let Some(table) = table
            && shown.iter().all(Option::is_some)
        {
            let words = edits.iter().zip(shown.into_iter().flatten());
            let words = words.filter_map(|(edit, shown)| edit.words(&table, shown)).flatten().collect();
            return Some(marked(table, is, &rows, &columns, words));
        }
        if whole {
            return None;
        }
        for (edit, shown) in edits.iter_mut().zip(shown) {
            if shown.is_none() {
                edit.merged = Merged::whole(edit.was, edit.is);
            }
        }
    }
    None
}

/// `written`, the table two versions are drawn as, read by the kit, with what either refers to, if it's read as one
/// table, as it is unless a cell's written as something the kit reads otherwise.
fn read(written: &str, was: &TopBlock, is: &TopBlock) -> Option<TopBlock> {
    // Definitions either refers to, which a cell of either may, `is`'s first, since the first of a label's is the one
    // that counts. A footnote's is a block of its own after the table.
    let source = format!("{written}{}{}", &is.source[is.shown..], &was.source[was.shown..]);
    let table = top_blocks(&source).into_iter().next()?;
    (table.table.is_some() && table.source[..table.shown].trim_end() == written.trim_end()).then_some(table)
}

/// `table` marked with how its rows and columns changed, and the words in them, standing where `is` does.
fn marked(
    mut table: TopBlock,
    is: &TopBlock,
    rows: &[Row],
    columns: &[Column],
    words: Vec<Words>,
) -> (TopBlock, Arc<TableMarks>) {
    table.flow = is.flow;
    let marks = TableMarks {
        rows: std::iter::once(None).chain(rows.iter().map(Row::mark)).collect(),
        columns: columns.iter().map(Column::mark).collect(),
        words,
    };
    (table, Arc::new(marks))
}

/// One version of a table, cell by cell, as each is written, which its rows are compared by, and as it shows, which
/// the words that changed in a cell are found in.
struct Grid<'a> {
    /// Its header's cells, then the alignment of each column.
    header: Vec<Cell<'a>>,
    aligns: &'a [ColumnAlign],
    /// Its body's rows, each with as many cells as its header.
    body: Vec<Vec<Cell<'a>>>,
}

impl<'a> Grid<'a> {
    /// `block` as a table, if it's one, with each cell as the kit's parser reads it, and one it reads none of in a
    /// short row empty.
    fn of(block: &'a TopBlock) -> Option<Self> {
        let table = block.table.as_ref()?;
        let row = |cells: &'a [TableCell]| -> Vec<Cell<'a>> {
            (0..table.aligns.len())
                .map(|column| {
                    let read = cells.get(column);
                    let written = read.and_then(|read| block.source.get(read.says()?)).unwrap_or("");
                    let leaf = read.and_then(|read| block.leaves.get(usize::try_from(read.key?).ok()?));
                    Cell { written, shows: leaf.map_or("", Leaf::shows), read }
                })
                .collect()
        };
        let (header, body) = table.rows.split_first()?;
        Some(Self { header: row(header), aligns: &table.aligns, body: body.iter().map(|cells| row(cells)).collect() })
    }
}

/// A column of the table the two versions are drawn as: which of each version's it is, if it's one of its.
struct Column {
    was: Option<usize>,
    is: Option<usize>,
}

impl Column {
    fn mark(&self) -> Option<Mark> {
        match (self.was, self.is) {
            (Some(_), None) => Some(Mark::Removed),
            (None, Some(_)) => Some(Mark::Added),
            _ => None,
        }
    }
}

/// The columns of the table `old` and `new` are drawn as, in order: those both have, matched by how their headers are
/// written, as `new` has them, and each run only one has where it has it, `old`'s first. `None` if none is in both,
/// since then nothing would show what a row was.
fn matched_columns<'a>(old: &Grid<'a>, new: &Grid<'a>) -> Option<Vec<Column>> {
    let names = |grid: &Grid<'a>| -> Vec<&'a str> { grid.header.iter().map(|cell| cell.written).collect() };
    let mut columns = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &names(old), &names(new)) {
        if let DiffOp::Equal { old_index, new_index, len } = op {
            columns.extend((0..len).map(|at| Column { was: Some(old_index + at), is: Some(new_index + at) }));
        } else {
            columns.extend(op.old_range().map(|was| Column { was: Some(was), is: None }));
            columns.extend(op.new_range().map(|is| Column { was: None, is: Some(is) }));
        }
    }
    columns.iter().any(|column| column.was.is_some() && column.is.is_some()).then_some(columns)
}

/// A body row of the table the two versions are drawn as, by where it is in each's body.
#[derive(Clone, Copy)]
enum Row {
    /// In both as it is.
    Kept { was: usize, is: usize },
    /// In both, changed.
    Changed { was: usize, is: usize },
    /// Only in the version before.
    Removed { was: usize },
    /// Only in the version after.
    Added { is: usize },
}

impl Row {
    fn mark(&self) -> Option<Mark> {
        match self {
            Self::Kept { .. } | Self::Changed { .. } => None,
            Self::Removed { .. } => Some(Mark::Removed),
            Self::Added { .. } => Some(Mark::Added),
        }
    }
}

/// The body rows of the table `old` and `new` are drawn as, in order: those both have, and each run only one has
/// where it has it. They're compared by how their cells in the columns both have are written, trimmed, so a link that
/// goes elsewhere is a change, and space around a cell isn't. In a run, a row removed and the first row added after
/// the last one it was paired with that has a cell in common with it, one that says something, are one row changed.
/// What's left of the run is rows removed and added, each where it is, the removed first.
fn matched_rows<'a>(old: &Grid<'a>, new: &Grid<'a>, columns: &[Column]) -> Vec<Row> {
    let shared: Vec<(usize, usize)> = columns.iter().filter_map(|column| column.was.zip(column.is)).collect();
    let says = |grid: &Grid<'a>, side: fn(&(usize, usize)) -> usize| {
        let says = |row: &Vec<Cell<'a>>| shared.iter().map(|at| row[side(at)].written).collect();
        grid.body.iter().map(says).collect::<Vec<Vec<&'a str>>>()
    };
    let (was, is) = (says(old, |(was, _)| *was), says(new, |(_, is)| *is));
    let in_common = |old: usize, new: usize| was[old].iter().zip(&is[new]).any(|(a, b)| !a.is_empty() && a == b);
    let mut rows = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &was, &is) {
        if let DiffOp::Equal { old_index, new_index, len } = op {
            rows.extend((0..len).map(|at| Row::Kept { was: old_index + at, is: new_index + at }));
            continue;
        }
        let added = op.new_range();
        let mut next = added.start;
        for was in op.old_range() {
            match (next..added.end).find(|is| in_common(was, *is)) {
                Some(is) => {
                    rows.extend((next..is).map(|is| Row::Added { is }));
                    rows.push(Row::Changed { was, is });
                    next = is + 1;
                }
                None => rows.push(Row::Removed { was }),
            }
        }
        rows.extend((next..added.end).map(|is| Row::Added { is }));
    }
    rows
}

/// A cell that changed in a row both have, in a column both have, as `row` and `column` of the table drawn, whose
/// header is row 0.
struct Edit<'a> {
    row: usize,
    column: usize,
    was: Cell<'a>,
    is: Cell<'a>,
    merged: Merged,
}

/// The cells that changed in the rows that changed, in the columns both have, row by row.
fn edits<'a>(old: &Grid<'a>, new: &Grid<'a>, columns: &[Column], rows: &[Row]) -> Vec<Edit<'a>> {
    let mut edits = Vec::new();
    for (row, at) in rows.iter().zip(1..) {
        let Row::Changed { was, is } = *row else { continue };
        for (column, ix) in columns.iter().zip(0..) {
            let (Some(old_at), Some(new_at)) = (column.was, column.is) else { continue };
            let (was, is) = (old.body[was][old_at], new.body[is][new_at]);
            if was.written != is.written {
                edits.push(Edit { row: at, column: ix, was, is, merged: Merged::of(was, is) });
            }
        }
    }
    edits
}

impl Edit<'_> {
    /// Where what was removed and added show in `table`, the table drawn, whose cell this is written at `at` in.
    fn shown(&self, table: &TopBlock, at: usize) -> Option<Placed> {
        let drawn = table.table.as_ref()?.rows.get(self.row)?.get(self.column)?;
        let shows = table.leaves.get(usize::try_from(drawn.key?).ok()?)?.shows();
        self.merged.shown(drawn, at, shows, (self.was.shows, self.is.shows))
    }

    /// The words `shown` marks, by the leaf of `table` this cell is drawn as.
    fn words(&self, table: &TopBlock, shown: Placed) -> Option<[Words; 2]> {
        let leaf = table.table.as_ref()?.rows.get(self.row)?.get(self.column)?.key?;
        Some([
            Words { leaf, ranges: shown.removed, mark: Mark::Removed },
            Words { leaf, ranges: shown.added, mark: Mark::Added },
        ])
    }
}

/// The table `old` and `new` are drawn as, written as Markdown: each column's header and alignment as `new` has it,
/// or `old` for a column only it has, and each cell as the version its row is from has it, or for a row both have, in
/// a column only `old` has, as `old` has it, and in one both have, as its edit merges it, if it changed. A cell its
/// row's version doesn't have is empty. With it, where each of `edits`' cells is written in it, in their order.
fn written(
    old: &Grid<'_>,
    new: &Grid<'_>,
    columns: &[Column],
    rows: &[Row],
    edits: &[Edit<'_>],
) -> (String, Vec<usize>) {
    fn cell<'a>(row: Option<&Vec<Cell<'a>>>, at: Option<usize>) -> &'a str {
        row.zip(at).map_or("", |(row, at)| row[at].written)
    }
    let line = |cells: Vec<&str>| format!("| {} |\n", cells.join(" | "));
    let header = columns.iter().map(|column| match column.is {
        Some(_) => cell(Some(&new.header), column.is),
        None => cell(Some(&old.header), column.was),
    });
    let aligns = columns.iter().map(|column| {
        let new_one = column.is.and_then(|is| new.aligns.get(is));
        match new_one.or_else(|| column.was.and_then(|was| old.aligns.get(was))) {
            None | Some(ColumnAlign::None) => "---",
            Some(ColumnAlign::Left) => ":--",
            Some(ColumnAlign::Center) => ":-:",
            Some(ColumnAlign::Right) => "--:",
        }
    });
    let mut written = line(header.collect()) + &line(aligns.collect());
    let mut at = vec![0; edits.len()];
    for (row, ix) in rows.iter().zip(1..) {
        written += "|";
        for (column, column_ix) in columns.iter().zip(0..) {
            let edit = edits.iter().position(|edit| edit.row == ix && edit.column == column_ix);
            let text = match (*row, edit.and_then(|edit| edits.get(edit))) {
                (_, Some(edit)) => edit.merged.written.as_str(),
                (Row::Kept { is, .. } | Row::Changed { is, .. }, None) if column.is.is_some() => {
                    cell(new.body.get(is), column.is)
                }
                (Row::Kept { was, .. } | Row::Changed { was, .. } | Row::Removed { was }, None) => {
                    cell(old.body.get(was), column.was)
                }
                (Row::Added { is }, None) => cell(new.body.get(is), column.is),
            };
            written += " ";
            if let Some(edit) = edit {
                at[edit] = written.len();
            }
            written += text;
            written += " |";
        }
        written += "\n";
    }
    (written, at)
}
