use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use code_view::{Change, Height, Lines, Rows};
use gpui_kit::Pixels;
use protocol::model::DiffSide;

use super::super::layout::{Band, Row};
use super::super::sides::{Side, Sides};
use super::column::{Column, CommentAt, Shown, key_of_line};
use crate::patch::{FilePatch, LineKind};

/// How many lines tall a fold is: one, so it takes no more room than a line of the code it stands for.
const FOLD_LINES: usize = 1;

/// The diff's lines for a code viewer, one column's or the old side's then the new's, each with where a comment on
/// each of its lines goes, and the rows the diff draws between them, by their key.
pub struct Fed {
    pub columns: Vec<(Lines, Vec<CommentAt>)>,
    pub bands: HashMap<u64, Band>,
}

impl Fed {
    /// Each hunk is one edit. Opening unchanged lines moves it down in the viewer without changing its number.
    pub fn edit_rows(&self, file: &FilePatch) -> Vec<usize> {
        let [(_, lines)] = self.columns.as_slice() else { return Vec::new() };
        let mut rows = lines.iter().enumerate();
        file.hunks()
            .iter()
            .filter_map(|hunk| {
                let first = match hunk.lines().first()?.kind {
                    LineKind::Removed => (DiffSide::Old, hunk.old_start()),
                    LineKind::Same | LineKind::Added => (DiffSide::New, hunk.new_start()),
                };
                rows.find_map(|(row, at)| (*at == Some(first)).then_some(row))
            })
            .collect()
    }
}

/// The highest line the numbers of `file` can show, on either side, whatever's open, given how many lines the file
/// had, `whole`, where that's known, so the numbers' lane is as wide from the start as it will be.
pub(in super::super) fn highest(file: &FilePatch, whole: Option<u32>) -> u32 {
    // The last line each side's changes reach, and how many the file had after it.
    let last =
        file.hunks().last().map_or((0, 0), |hunk| (hunk.old_end().saturating_sub(1), hunk.new_end().saturating_sub(1)));
    let after = whole.map_or(0, |length| length.saturating_sub(last.0));
    last.0.max(last.1) + after
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Split,
    Unified,
    /// One number per line, and room to tap a fold.
    Compact,
}

/// `rows` laid out from `sides`, in two columns in the split view, with the line `marked` a comment is being written
/// on. The numbers' lane is as wide as `highest`, the file's highest line, and at least `gutter`. Made off the main
/// thread, since a whole file can be long.
pub(in super::super) fn feed(
    rows: &[Row],
    sides: &Sides,
    format: Format,
    marked: CommentAt,
    (highest, gutter): (u32, Pixels),
) -> Fed {
    let mut columns: Vec<Column> = match format {
        Format::Split => vec![Column::new(1), Column::new(1)],
        Format::Unified => vec![Column::new(2)],
        Format::Compact => vec![Column::new(1)],
    };
    let mut drawn = HashMap::new();
    for row in rows {
        match row {
            Row::Line { kind, old, new } => columns[0].line(one_column(*kind, *old, *new, sides, format), marked),
            Row::Pair { old, new, same } => {
                let paired = new.filter(|_| *same).map(|new| (DiffSide::New, new));
                for (column, (side, line, change, at)) in columns.iter_mut().zip([
                    (&sides.old, *old, Change::Removed, paired.or(old.map(|old| (DiffSide::Old, old)))),
                    (&sides.new, *new, Change::Added, new.map(|new| (DiffSide::New, new))),
                ]) {
                    // A line both sides have is the same line on both, by its old number.
                    let key = if *same {
                        key_of_line(*old, *new)
                    } else {
                        key_of_line(line.filter(|_| change == Change::Removed), line)
                    };
                    match line {
                        Some(number) => column.line(beside(side, number, (!same).then_some(change), at, key), marked),
                        None => column.rows(Rows::Filler(1)),
                    }
                }
            }
            Row::Band(band) => {
                let (key, height) = (key_of(band), height_of(band, format));
                drawn.insert(key, band.clone());
                for column in &mut columns {
                    column.rows(Rows::Drawn { key, height });
                }
            }
        }
    }
    Fed { columns: columns.into_iter().map(|column| column.finish(highest, gutter)).collect(), bands: drawn }
}

/// A line both sides have is shown as the new side has it, and a comment on it goes on the new side, which is the one
/// the agent will read.
fn one_column(kind: LineKind, old: Option<u32>, new: Option<u32>, sides: &Sides, format: Format) -> Shown<'_> {
    let (side, number, change, at) = match kind {
        LineKind::Removed => (&sides.old, old, Some(Change::Removed), old.map(|old| (DiffSide::Old, old))),
        LineKind::Added => (&sides.new, new, Some(Change::Added), new.map(|new| (DiffSide::New, new))),
        LineKind::Same => (&sides.new, new, None, new.map(|new| (DiffSide::New, new))),
    };
    Shown {
        line: number.and_then(|number| side.line(number)),
        numbers: if format == Format::Compact { vec![number] } else { vec![old, new] },
        change,
        words: number.filter(|_| change.is_some()).map_or(&[], |number| side.changed(number)),
        at,
        key: if kind == LineKind::Added { key_of_line(None, new) } else { key_of_line(old, new) },
    }
}

fn beside(side: &Side, number: u32, change: Option<Change>, at: CommentAt, key: u64) -> Shown<'_> {
    Shown {
        line: side.line(number),
        numbers: vec![Some(number)],
        change,
        words: if change.is_some() { side.changed(number) } else { &[] },
        at,
        key,
    }
}

/// Which band it is, and what's in it, so one drawn another way, as a comment edited, is measured again.
pub fn key_of(band: &Band) -> u64 {
    let mut hasher = DefaultHasher::new();
    match band {
        Band::Fold(fold) => ("fold", fold.old.start).hash(&mut hasher),
        Band::Comment(id) => ("comment", id).hash(&mut hasher),
        Band::Draft => "draft".hash(&mut hasher),
    }
    hasher.finish()
}

fn height_of(band: &Band, format: Format) -> Height {
    match band {
        Band::Fold(_) => Height::Lines(if format == Format::Compact { 2 } else { FOLD_LINES }),
        Band::Comment(_) | Band::Draft => Height::Content,
    }
}
