//! The words are compared as the cell shows them, and put back as each version writes them, so a word in inline code or
//! a link's text is put back there. A cell whose words can't be put together so is written whole as it was, then as it
//! is.

use std::ops::Range;

use crate::texts::TableCell;

#[derive(Clone, Copy)]
pub(super) struct Cell<'a> {
    pub(super) written: &'a str,
    pub(super) shows: &'a str,
    pub(super) read: Option<&'a TableCell>,
}

/// A cell's two versions written as one, with the room put between a word removed and the word added after it, which
/// neither version has.
pub(super) struct Merged {
    pub(super) written: String,
    removed: Vec<Range<usize>>,
    added: Vec<Range<usize>>,
    room: Vec<Range<usize>>,
}

/// Trimmed of space at their ends.
pub(super) struct Placed {
    pub(super) removed: Vec<Range<usize>>,
    pub(super) added: Vec<Range<usize>>,
}

impl Merged {
    pub(super) fn of(was: Cell<'_>, is: Cell<'_>) -> Self {
        Self::by_word(was, is).unwrap_or_else(|| Self::whole(was, is))
    }

    pub(super) fn whole(was: Cell<'_>, is: Cell<'_>) -> Self {
        let mut merged = Self { written: String::new(), removed: Vec::new(), added: Vec::new(), room: Vec::new() };
        let pushed = merged.push(was.written);
        merged.removed.push(pushed);
        if !was.written.is_empty() && !is.written.is_empty() {
            let pushed = merged.push(" ");
            merged.room.push(pushed);
        }
        let pushed = merged.push(is.written);
        merged.added.push(pushed);
        merged
    }

    /// `None` if a run can't be found where each writes it, if none changed, or if what's the same in both isn't
    /// written as `was` writes it, since then a change to how it's written, such as where a link goes, wouldn't show.
    fn by_word(was: Cell<'_>, is: Cell<'_>) -> Option<Self> {
        let (old, new) = (Mapped::of(was)?, Mapped::of(is)?);
        let stretches = look::word_stretches(was.shows, is.shows)?;
        let mut merged = Self { written: String::new(), removed: Vec::new(), added: Vec::new(), room: Vec::new() };
        // How much of `is` is in `merged` so far.
        let mut copied = 0;
        for stretch in stretches.iter().filter(|stretch| stretch.diffed == look::Diffed::Changed) {
            let at = new.at(stretch.new.start)?;
            merged.written.push_str(is.written.get(copied..at)?);
            copied = at;
            if !stretch.old.is_empty() {
                let lost = old.source(stretch.old.clone())?;
                let pushed = merged.push(was.written.get(lost)?);
                merged.removed.push(pushed);
                let next = is.written.get(at..)?.chars().next();
                let ends_a_word = !merged.written.ends_with(char::is_whitespace);
                if ends_a_word && next.is_some_and(|next| !next.is_whitespace()) {
                    let pushed = merged.push(" ");
                    merged.room.push(pushed);
                }
            }
            if !stretch.new.is_empty() {
                let gained = new.source(stretch.new.clone())?;
                let start = merged.written.len() + gained.start.checked_sub(copied)?;
                merged.added.push(start..start + gained.len());
            }
        }
        if merged.removed.is_empty() && merged.added.is_empty() {
            return None;
        }
        merged.written.push_str(is.written.get(copied..)?);
        (without(&merged.written, &[&merged.added, &merged.room]) == was.written).then_some(merged)
    }

    fn push(&mut self, text: &str) -> Range<usize> {
        let start = self.written.len();
        self.written.push_str(text);
        start..self.written.len()
    }

    /// `None` unless taking out what was added gives what `was` shows, and taking out what was removed gives what `is`
    /// does, so the marks are on the words they're for.
    pub(super) fn shown(&self, drawn: &TableCell, at: usize, shows: &str, (was, is): (&str, &str)) -> Option<Placed> {
        let placed = |ranges: &[Range<usize>]| -> Option<Vec<Range<usize>>> {
            let ranges = ranges.iter().filter(|range| !range.is_empty());
            ranges.map(|range| drawn.shown_range(at + range.start..at + range.end)).collect()
        };
        let (removed, added, room) = (placed(&self.removed)?, placed(&self.added)?, placed(&self.room)?);
        if without(shows, &[&added, &room]) != was || without(shows, &[&removed, &room]) != is {
            return None;
        }
        Some(Placed { removed: trimmed(shows, removed)?, added: trimmed(shows, added)? })
    }
}

struct Mapped<'a> {
    cell: Cell<'a>,
    read: &'a TableCell,
    /// Where it's written in its table's source.
    from: usize,
}

impl<'a> Mapped<'a> {
    fn of(cell: Cell<'a>) -> Option<Self> {
        let read = cell.read?;
        Some(Self { cell, read, from: read.says()?.start })
    }

    fn source(&self, shown: Range<usize>) -> Option<Range<usize>> {
        let source = self.read.source_range(shown)?;
        Some(source.start.checked_sub(self.from)?..source.end.checked_sub(self.from)?)
    }

    /// Where the character there came from, or its end after the last character.
    fn at(&self, offset: usize) -> Option<usize> {
        let shows = self.cell.shows;
        match shows.get(offset..)?.chars().next() {
            Some(next) => Some(self.source(offset..offset + next.len_utf8())?.start),
            None if shows.is_empty() => Some(self.cell.written.len()),
            None => {
                let last = shows.get(..offset)?.chars().next_back()?;
                Some(self.source(offset - last.len_utf8()..offset)?.end)
            }
        }
    }
}

fn without(text: &str, out: &[&[Range<usize>]]) -> String {
    let out = |at: usize| out.iter().any(|ranges| ranges.iter().any(|range| range.contains(&at)));
    text.char_indices().filter(|(at, _)| !out(*at)).map(|(_, c)| c).collect()
}

/// Left out if that's all it is. `None` if one isn't of `text`.
fn trimmed(text: &str, ranges: Vec<Range<usize>>) -> Option<Vec<Range<usize>>> {
    let mut trimmed = Vec::new();
    for range in ranges {
        let marked = text.get(range.clone())?;
        let start = range.start + marked.len() - marked.trim_start().len();
        trimmed.push(start..start + marked.trim().len());
    }
    Some(trimmed.into_iter().filter(|range| !range.is_empty()).collect())
}
