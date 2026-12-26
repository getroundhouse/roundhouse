use std::ops::Range;
use std::time::{Duration, Instant};

use similar::DiffTag;
use similar::algorithms::Capture;
use similar::algorithms::myers::diff_deadline_raw;

use crate::hunk::{Hunk, Kind, Line, Patch, Side, lines};
use crate::placing::Positions;

/// As git's diff has, so a patch reads as the diff tab shows the same change.
const CONTEXT_LINES: usize = 3;

/// Long enough to diff any edit a person types, and short enough that a text rewritten whole doesn't hold up a save or
/// a merge. Past it the diff is coarser: a run it gives starts and ends where the texts differ, but may hold lines both
/// have. A patch made of it is as exact, and a merge takes it as a clash, as [`Diff::finished`] says.
pub(crate) const MOST_DIFFING: Duration = Duration::from_millis(500);

impl Patch {
    /// The patch that makes `after` of `before`, or `None` where they're the same.
    ///
    /// A hunk is found by its lines alone where it's applied over other changes, so each hunk's context is widened
    /// until its lines are found once in `before` and the hunk as it leaves them nowhere there, and the other way round
    /// in `after`, so it can't go in the wrong place or twice. Where even the whole text can't tell two places apart,
    /// as when a line is added to a run of the same line, the hunk is the whole text, and applies only where all of it
    /// is found once, as in `before`.
    pub fn between(before: &str, after: &str) -> Option<Patch> {
        Self::between_by(before, after, Instant::now() + MOST_DIFFING)
    }

    /// As [`Patch::between`], with the diff cut short at `deadline`.
    pub(crate) fn between_by(before: &str, after: &str, deadline: Instant) -> Option<Patch> {
        let (old, new) = (lines(before), lines(after));
        let changes = changes(&old, &new, deadline).changes;
        if changes.is_empty() {
            return None;
        }
        let (in_old, in_new) = (Positions::of(&old), Positions::of(&new));
        let mut groups: Vec<Group> =
            (0..changes.len()).map(|at| Group { first: at, last: at, context: CONTEXT_LINES }).collect();
        loop {
            groups = joined(groups, &changes, old.len());
            let mut widened = false;
            for group in &mut groups {
                let hunk = group.hunk(&changes, &old, &new);
                if !group.is_whole(&changes, old.len()) && !settles(&hunk, &in_old, &in_new) {
                    group.context = group.context.saturating_mul(2);
                    widened = true;
                }
            }
            if !widened {
                break;
            }
        }
        Some(Patch { hunks: groups.iter().map(|group| group.hunk(&changes, &old, &new)).collect() })
    }
}

/// A run of lines that differ, in each text.
pub(crate) struct Change {
    pub(crate) old: Range<usize>,
    pub(crate) new: Range<usize>,
}

/// The runs of lines that differ between two texts, as [`changes`] finds them.
pub(crate) struct Diff {
    pub(crate) changes: Vec<Change>,
    /// Whether it finished before its deadline. One that didn't may give a run of lines replaced by as many where only
    /// some of them changed, or put lines added at a run's edge, so its runs can't be set against another diff's.
    pub(crate) finished: bool,
}

/// By each run's length, not where `similar` says it is: an added run's place in the old text can be where the whole
/// changed run starts, before the run removed ahead of it. Without `similar`'s compacting, which can give a change
/// before the one above it, and without its heuristics, which can give a coarser diff before the deadline.
pub(crate) fn changes<T: PartialEq>(old: &[T], new: &[T], deadline: Instant) -> Diff {
    let mut ops = Capture::new();
    let Ok(()) = diff_deadline_raw(&mut ops, old, 0..old.len(), new, 0..new.len(), Some(deadline));
    let mut changes: Vec<Change> = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    for op in ops.into_ops() {
        let (tag, old_run, new_run) = op.as_tag_tuple();
        let (old_end, new_end) = (old_at + old_run.len(), new_at + new_run.len());
        if tag != DiffTag::Equal {
            match changes.last_mut() {
                Some(last) if (last.old.end, last.new.end) == (old_at, new_at) => {
                    (last.old.end, last.new.end) = (old_end, new_end);
                }
                _ => changes.push(Change { old: old_at..old_end, new: new_at..new_end }),
            }
        }
        (old_at, new_at) = (old_end, new_end);
    }
    // Checked after, which takes a diff that finished just in time as cut short, so lines are paired only where sure.
    Diff { changes, finished: Instant::now() < deadline }
}

/// The changes one hunk holds, with `context` lines either side, as far as the text has them.
#[derive(Clone, Copy)]
struct Group {
    first: usize,
    last: usize,
    context: usize,
}

impl Group {
    fn old_span(&self, changes: &[Change], old_lines: usize) -> Range<usize> {
        let (first, last) = (&changes[self.first].old, &changes[self.last].old);
        first.start - self.context.min(first.start)..last.end + self.context.min(old_lines - last.end)
    }

    fn is_whole(&self, changes: &[Change], old_lines: usize) -> bool {
        self.old_span(changes, old_lines) == (0..old_lines)
    }

    /// Only once no group's context reaches into another's changes, so its context lines are lines both texts have.
    fn hunk(&self, changes: &[Change], old: &[&str], new: &[&str]) -> Hunk {
        let span = self.old_span(changes, old.len());
        let mut lines = Vec::new();
        let mut at = span.start;
        let line = |kind| move |text: &&str| Line { kind, text: (*text).to_string() };
        for change in &changes[self.first..=self.last] {
            lines.extend(old[at..change.old.start].iter().map(line(Kind::Same)));
            lines.extend(old[change.old.clone()].iter().map(line(Kind::Removed)));
            lines.extend(new[change.new.clone()].iter().map(line(Kind::Added)));
            at = change.old.end;
        }
        lines.extend(old[at..span.end].iter().map(line(Kind::Same)));
        Hunk { old_at: span.start, lines }
    }
}

/// `groups` with each that reaches the next joined to it, as git joins hunks whose context would meet, until none
/// does.
fn joined(mut groups: Vec<Group>, changes: &[Change], old_lines: usize) -> Vec<Group> {
    loop {
        let before = groups.len();
        let mut joined: Vec<Group> = Vec::with_capacity(groups.len());
        for group in groups {
            match joined.last_mut() {
                Some(last) if last.old_span(changes, old_lines).end >= group.old_span(changes, old_lines).start => {
                    (last.last, last.context) = (group.last, last.context.max(group.context));
                }
                _ => joined.push(group),
            }
        }
        if joined.len() == before {
            return joined;
        }
        groups = joined;
    }
}

/// Its lines are found once in the old text, and as it leaves them nowhere there, and the other way round in the new.
fn settles(hunk: &Hunk, in_old: &Positions, in_new: &Positions) -> bool {
    let (old, new) = (hunk.side(Side::Old), hunk.side(Side::New));
    in_old.of_side(hunk, &old, 0).len() == 1
        && in_old.of_side(hunk, &new, 0).is_empty()
        && in_new.of_side(hunk, &new, 0).len() == 1
        && in_new.of_side(hunk, &old, 0).is_empty()
}
