use std::convert::Infallible;
use std::time::{Duration, Instant};

use crate::hunk::lines;
use crate::making::{Change, MOST_DIFFING, changes};

/// What the person typed, `mine`, merged with another's change to the same text, `theirs`, both made of `base`: each
/// one's change where they don't overlap, and `None` where they do, unless both made the same change there.
pub fn merged(base: &str, theirs: &str, mine: &str) -> Option<String> {
    merge(base, theirs, mine, MOST_DIFFING, || Err(Clash)).ok()
}

/// As [`merged`], with mine kept where they overlap, so mine is whole and theirs stays wherever it can.
pub fn kept_over(base: &str, theirs: &str, mine: &str) -> String {
    let Ok(kept) = merge(base, theirs, mine, MOST_DIFFING, || Ok::<(), Infallible>(()));
    kept
}

/// As [`merged`] and [`kept_over`], with each diff given `within` rather than [`MOST_DIFFING`].
#[cfg(test)]
pub(crate) fn both_within(base: &str, theirs: &str, mine: &str, within: Duration) -> (Option<String>, String) {
    let Ok(kept) = merge(base, theirs, mine, within, || Ok::<(), Infallible>(()));
    (merge(base, theirs, mine, within, || Err(Clash)).ok(), kept)
}

/// A run of lines both changed, differently.
struct Clash;

/// The lines merge with every last line ended, and whether the merge ends with a line ending is merged apart, so that
/// no change of lines meets a change of the last ending:
///
/// - A last line with no ending is given the ending of the line before it in its text, or where it's the only line, the
///   ending the base's lines have, or a line feed where they have none. Given one, it's the same line as one that had
///   that ending, unless it ends in a CR, since `a\r` given a line feed isn't the line `a` with a CRLF. Two that end in
///   a CR are the same where they read the same.
/// - Whichever side changed whether its text ends with an ending from the base's says whether the merge does. An empty
///   text has no last line, so it changes nothing about that. Both can change it only from an empty base, and where
///   they do differently, they overlap, and `overlapping` says whether mine's is kept.
/// - A merge that ends with no ending has its last line's ending taken off: the one given it, where it was given one,
///   and its whole ending otherwise, so a CRLF line is left with no lone CR.
///
/// Changes overlap where they change a line both change, or where one puts lines in among lines the other changes.
/// Lines both put in at the same place overlap too, since which goes first can't be told. Lines put in where a change
/// of the other's ends or starts go after or before it. A change that replaces lines with as many is taken a line at a
/// time, so where both replaced lines, they overlap only on the lines both replaced. Where both changed a run
/// differently, `overlapping` says whether mine is kept there.
///
/// A diff cut short by `within` can place lines put in at a run's edge in either order, so where either is, the whole
/// text is taken to overlap, and `overlapping` says whether mine is kept whole.
fn merge<E>(
    base: &str,
    theirs: &str,
    mine: &str,
    within: Duration,
    overlapping: impl Fn() -> Result<(), E>,
) -> Result<String, E> {
    let alone = Text::ending_of(base);
    let [base_text, their_text, my_text] = [base, theirs, mine].map(|text| Text::of(text, alone));
    let base_lines = &base_text.lines;
    let mut all: Vec<(Whose, Change)> = Vec::new();
    for (whose, side) in [(Whose::Theirs, &their_text), (Whose::Mine, &my_text)] {
        let diff = changes(base_lines, &side.lines, Instant::now() + within);
        if !diff.finished {
            overlapping()?;
            return Ok(mine.to_string());
        }
        all.extend(diff.changes.into_iter().flat_map(line_by_line).map(|change| (whose, change)));
    }
    all.sort_by_key(|(_, change)| (change.old.start, change.old.end));
    let side_of = |whose: Whose| match whose {
        Whose::Theirs => &their_text.lines,
        Whose::Mine => &my_text.lines,
    };
    let mut merged: Vec<Line<'_>> = Vec::with_capacity(my_text.lines.len().max(their_text.lines.len()));
    let mut at = 0;
    for group in overlapping_runs(&all) {
        let span = group[0].1.old.start..group.iter().map(|(_, change)| change.old.end).max().unwrap_or(at);
        merged.extend(&base_lines[at..span.start]);
        let made_by = |whose: Whose| {
            let side = side_of(whose);
            let mut made: Vec<Line<'_>> = Vec::new();
            let mut from = span.start;
            for (_, change) in group.iter().filter(|(of, _)| *of == whose) {
                made.extend(&base_lines[from..change.old.start]);
                made.extend(&side[change.new.clone()]);
                from = change.old.end;
            }
            made.extend(&base_lines[from..span.end]);
            made
        };
        let changed_by = |whose: Whose| group.iter().any(|(of, _)| *of == whose);
        let run = match (changed_by(Whose::Theirs), changed_by(Whose::Mine)) {
            (true, false) => made_by(Whose::Theirs),
            (false, true) => made_by(Whose::Mine),
            (true, true) => {
                let (yours, ours) = (made_by(Whose::Theirs), made_by(Whose::Mine));
                if yours != ours {
                    overlapping()?;
                }
                ours
            }
            (false, false) => unreachable!("a run holds a change"),
        };
        merged.extend(run);
        at = span.end;
    }
    merged.extend(&base_lines[at..]);
    let ended = Text::merge_ends(&base_text, &their_text, &my_text, overlapping)?;
    Ok(Line::joined(&merged, ended))
}

/// A line as the merge takes it: as its text has it, and the ending it was given, where it's a last line that had none.
#[derive(Clone, Copy)]
struct Line<'t> {
    own: &'t str,
    given: &'static str,
}

impl Line<'_> {
    /// A last line given an ending that ends in a CR, as `a\r`, which isn't the line before a CRLF.
    fn ends_in_a_cr(&self) -> bool {
        !self.given.is_empty() && self.own.ends_with('\r')
    }

    /// `lines` as a text, its last line with no ending unless `ended`.
    fn joined(lines: &[Line<'_>], ended: bool) -> String {
        let mut text = String::with_capacity(lines.iter().map(|line| line.own.len() + line.given.len()).sum());
        for line in lines {
            text.push_str(line.own);
            text.push_str(line.given);
        }
        if !ended && let Some(last) = lines.last() {
            let ending = match last.given {
                "" if last.own.ends_with("\r\n") => 2,
                "" => usize::from(last.own.ends_with('\n')),
                given => given.len(),
            };
            text.truncate(text.len() - ending);
        }
        text
    }
}

/// The same line, each with its ending, as the diff compares them.
impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        // Where the shorter's own text is the start of the longer's, the rest of the longer's is the start of what the
        // shorter was given, so the two are the same text without joining either.
        let (short, long) = if self.own.len() <= other.own.len() { (self, other) } else { (other, self) };
        let same_text =
            || long.own.strip_prefix(short.own).is_some_and(|rest| short.given.strip_prefix(rest) == Some(long.given));
        match (self.ends_in_a_cr(), other.ends_in_a_cr()) {
            // Each is a last line with no ending, whatever the line before it ends with.
            (true, true) => self.own == other.own,
            (false, false) => same_text(),
            (true, false) | (false, true) => false,
        }
    }
}

/// A text's lines, each with an ending, and whether it ends with one, which an empty text doesn't say.
struct Text<'t> {
    lines: Vec<Line<'t>>,
    ends: Option<bool>,
}

impl<'t> Text<'t> {
    /// `text`'s last line with no ending is given the ending of the line before it, or `alone` where it's the only one.
    fn of(text: &'t str, alone: &'static str) -> Self {
        let mut lines: Vec<Line<'t>> = lines(text).into_iter().map(|own| Line { own, given: "" }).collect();
        let before = lines.len().checked_sub(2).map(|at| Self::ending(lines[at].own));
        if let Some(last) = lines.last_mut().filter(|last| !last.own.ends_with('\n')) {
            last.given = before.unwrap_or(alone);
        }
        Text { ends: (!text.is_empty()).then(|| text.ends_with('\n')), lines }
    }

    /// Whether the merge of the three ends with a line ending, by the rule [`merge`] says.
    fn merge_ends<E>(
        base: &Self,
        theirs: &Self,
        mine: &Self,
        overlapping: impl Fn() -> Result<(), E>,
    ) -> Result<bool, E> {
        let changed = |text: &Self| text.ends.is_some() && text.ends != base.ends;
        let ends = match (changed(theirs), changed(mine)) {
            (true, true) if theirs.ends != mine.ends => {
                overlapping()?;
                mine.ends
            }
            (true, _) => theirs.ends,
            (false, true) => mine.ends,
            (false, false) => base.ends,
        };
        Ok(ends != Some(false))
    }

    /// The ending the lines of `base` have, as the first of them with one has it, or a line feed.
    fn ending_of(base: &str) -> &'static str {
        lines(base).into_iter().find(|line| line.ends_with('\n')).map_or("\n", Self::ending)
    }

    fn ending(line: &str) -> &'static str {
        if line.ends_with("\r\n") { "\r\n" } else { "\n" }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Whose {
    Theirs,
    Mine,
}

/// A change that replaces lines with as many as a change to each line, and any other as it is.
fn line_by_line(change: Change) -> Vec<Change> {
    let (old, new) = (change.old.clone(), change.new.clone());
    if old.len() > 1 && old.len() == new.len() {
        old.zip(new).map(|(old, new)| Change { old: old..old + 1, new: new..new + 1 }).collect()
    } else {
        vec![change]
    }
}

/// The changes in runs that overlap, in order down the base. A change joins the run before it where it changes a line
/// the run covers or puts lines in among them, or puts lines in where the run's last lines put in go.
fn overlapping_runs(all: &[(Whose, Change)]) -> Vec<&[(Whose, Change)]> {
    let mut groups: Vec<&[(Whose, Change)]> = Vec::new();
    let (mut first, mut end, mut put_in_at) = (0, 0, None);
    for (at, (_, change)) in all.iter().enumerate() {
        let joins = change.old.start < end || (change.old.is_empty() && put_in_at == Some(change.old.start));
        if at > 0 && !joins {
            groups.push(&all[first..at]);
            (first, end, put_in_at) = (at, 0, None);
        }
        end = end.max(change.old.end);
        if change.old.is_empty() {
            put_in_at = Some(change.old.start);
        }
    }
    if first < all.len() {
        groups.push(&all[first..]);
    }
    groups
}
