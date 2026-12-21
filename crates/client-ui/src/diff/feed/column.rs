use std::mem::take;
use std::ops::Range;

use code_view::{At, Between, Change, Colours, Feed, Gutter, Lines, Numbers, Rows, Tint};
use gpui_kit::{HighlightStyle, Pixels};
use protocol::model::DiffSide;

use super::super::layout::Band;
use super::super::sides::Line;

/// The key of the line standing in for a side with none.
const STAND_IN: u64 = u64::MAX;

/// Which line of the file a line is, by its number on the old side, where it has one, since those stay the same as the
/// diff is read again, or else by its number on the new side.
pub(super) fn key_of_line(old: Option<u32>, new: Option<u32>) -> u64 {
    match (old, new) {
        (Some(old), _) => u64::from(old),
        (None, Some(new)) => 1 << 32 | u64::from(new),
        (None, None) => STAND_IN,
    }
}

/// Where a comment on a line goes: the side and the line's number there. A row standing in for no line has none.
pub type CommentAt = Option<(DiffSide, u32)>;

/// An unchanged line has both numbers. A click on either copy refers to the new file,
/// but a drag down the left column needs the old numbers all the way through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommentLine {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub before: Before,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Before {
    #[default]
    Line,
    Comment,
    Fold,
}

impl CommentLine {
    pub fn at(self) -> CommentAt {
        self.new.map(|n| (DiffSide::New, n)).or_else(|| self.old.map(|n| (DiffSide::Old, n)))
    }
}

/// A line of the diff, as one editor shows it.
pub(super) struct Shown<'a> {
    pub(super) line: Option<&'a Line>,
    /// One for each column of numbers.
    pub(super) numbers: Vec<Option<u32>>,
    pub(super) change: Option<Change>,
    /// The words that changed, by byte range of its text.
    pub(super) words: &'a [Range<usize>],
    pub(super) at: CommentLine,
    /// Which line it is, the same as lines open around it or the diff is read again.
    pub(super) key: u64,
}

/// One editor's lines, made line by line: its text, which ends without a line ending, so each line is a line of the
/// editor's, their colours and what's shown beside them, and where a comment on each goes.
pub(super) struct Column {
    text: String,
    colours: Vec<(Range<usize>, HighlightStyle)>,
    words: Vec<(Range<usize>, Change)>,
    columns: Vec<Vec<Option<u32>>>,
    signs: Vec<Option<Change>>,
    tints: Vec<(usize, Tint)>,
    between: Vec<Between>,
    at: Vec<CommentLine>,
    keys: Vec<u64>,
    lines: usize,
    /// The rows before its first line, which go above it once it has one.
    before: Vec<Rows>,
    previous: Before,
}

impl Column {
    pub(super) fn new(columns: usize) -> Self {
        Self {
            text: String::new(),
            colours: Vec::new(),
            words: Vec::new(),
            columns: vec![Vec::new(); columns],
            signs: Vec::new(),
            tints: Vec::new(),
            between: Vec::new(),
            at: Vec::new(),
            keys: Vec::new(),
            lines: 0,
            before: Vec::new(),
            previous: Before::Line,
        }
    }

    /// `marked` is the line a comment is being written on.
    pub(super) fn line(&mut self, shown: Shown<'_>, marked: CommentAt) {
        if self.lines > 0 {
            self.text.push('\n');
        }
        let start = self.text.len();
        if let Some(line) = shown.line {
            self.text.push_str(&line.text);
            let moved = |range: &Range<usize>| start + range.start..start + range.end;
            self.colours.extend(line.styles.iter().map(|(range, style)| (moved(range), *style)));
            if let Some(change) = shown.change {
                self.words.extend(shown.words.iter().map(|range| (moved(range), change)));
            }
        }
        for (column, number) in self.columns.iter_mut().zip(shown.numbers) {
            column.push(number);
        }
        self.signs.push(shown.change);
        let tint = match shown.change {
            _ if marked.is_some() && shown.at.at() == marked => Some(Tint::Marked),
            Some(change) => Some(Tint::Changed(change)),
            None => None,
        };
        self.tints.extend(tint.map(|tint| (self.lines, tint)));
        self.at.push(CommentLine { before: take(&mut self.previous), ..shown.at });
        self.keys.push(shown.key);
        if self.lines == 0 {
            for rows in take(&mut self.before) {
                self.put(At::Above(0), rows);
            }
        }
        self.lines += 1;
    }

    pub(super) fn band(&mut self, band: &Band, rows: Rows) {
        if matches!(band, Band::Fold(_)) {
            self.previous = Before::Fold;
        } else if self.previous != Before::Fold {
            self.previous = Before::Comment;
        }
        self.rows(rows);
    }

    /// Rows after the last line so far.
    pub(super) fn rows(&mut self, rows: Rows) {
        match self.lines.checked_sub(1) {
            Some(last) => self.put(At::Below(last), rows),
            None => self.before.push(rows),
        }
    }

    /// The lines, and where a comment on each goes. The numbers' lane is as wide as `highest`, the file's highest
    /// line, and at least `least` wide, so what the diff draws in it between lines fits.
    pub(super) fn finish(mut self, highest: u32, least: Pixels) -> (Lines, Vec<CommentLine>) {
        if self.lines == 0 {
            self.stand_in();
        }
        let feed = Feed {
            numbers: Numbers::Given(Gutter::new(self.columns, self.signs, highest, least)),
            tints: self.tints,
            words: self.words,
            between: self.between,
            keys: self.keys,
        };
        (Lines::new(self.text, Colours::Given(self.colours)).with_feed(feed), self.at)
    }

    /// A side with no lines, as the old side of an added file has none, still has the editor's one empty line, which
    /// stands in for the first filler row, so its rows line up with the other side's.
    fn stand_in(&mut self) {
        for column in &mut self.columns {
            column.push(None);
        }
        self.signs.push(None);
        self.at.push(CommentLine::default());
        self.keys.push(STAND_IN);
        let before = take(&mut self.before);
        let filler = before.iter().position(|rows| matches!(rows, Rows::Filler(_)));
        let mut at = At::Above(0);
        for (ix, rows) in before.into_iter().enumerate() {
            match rows {
                Rows::Filler(count) if Some(ix) == filler => {
                    self.tints.push((0, Tint::Filler));
                    at = At::Below(0);
                    if count > 1 {
                        self.put(at, Rows::Filler(count - 1));
                    }
                }
                Rows::Filler(_) | Rows::Drawn { .. } => self.put(at, rows),
            }
        }
    }

    /// Filler rows next to each other are one.
    fn put(&mut self, at: At, rows: Rows) {
        if let (Rows::Filler(more), Some(Between { at: last, rows: Rows::Filler(count) })) =
            (rows, self.between.last_mut())
            && *last == at
        {
            *count += more;
            return;
        }
        self.between.push(Between { at, rows });
    }
}
