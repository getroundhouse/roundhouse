use std::collections::HashMap;
use std::hash::{BuildHasher as _, RandomState};
use std::ops::Range;

use crate::hunk::{Hunk, Patch, Side};

impl Patch {
    /// The text with each hunk's `from` side, at the line the patch says it's at, made the other side. `None` unless
    /// every hunk's `from` side is there, and a hunk that ends the text ends it.
    pub(crate) fn at_its_lines(&self, lines: &[&str], from: Side) -> Option<String> {
        let (mut removed, mut added) = (0, 0);
        let mut spans = Vec::with_capacity(self.hunks.len());
        for hunk in &self.hunks {
            let (old, new) = (hunk.side(Side::Old), hunk.side(Side::New));
            let (old_lines, new_lines) = (old.len(), new.len());
            let (at, found, other) = match from {
                Side::Old => (hunk.old_at, old, new),
                // Where the hunks above it moved it to.
                Side::New => (hunk.old_at.checked_add(added)?.checked_sub(removed)?, new, old),
            };
            if lines.get(at..)?.get(..found.len())? != found.as_slice()
                || (hunk.ends_the_text() && at + found.len() != lines.len())
            {
                return None;
            }
            spans.push((at..at + found.len(), other));
            (removed, added) = (removed + old_lines, added + new_lines);
        }
        Some(replaced(lines, spans))
    }

    /// The text with each hunk made its new side, where the hunk is found once after the hunk above it as the patch
    /// was made from it, and nowhere as the patch leaves it. `None` otherwise, since a hunk found twice could go in the
    /// wrong place, and one found as the patch leaves it could be applied a second time. Nor is one found only as the
    /// patch leaves it taken as applied, since another change can leave the same lines.
    pub(crate) fn where_found(&self, lines: &[&str]) -> Option<String> {
        let positions = Positions::of(lines);
        let mut spans = Vec::with_capacity(self.hunks.len());
        let mut from = 0;
        for hunk in &self.hunks {
            let (old, new) = (hunk.side(Side::Old), hunk.side(Side::New));
            let (as_was, as_left) = (positions.of_side(hunk, &old, from), positions.of_side(hunk, &new, from));
            let ([start], []) = (as_was.as_slice(), as_left.as_slice()) else { return None };
            from = start + old.len();
            spans.push((*start..from, new));
        }
        Some(replaced(lines, spans))
    }
}

/// Where each line of a text is, and a hash of its lines up to each, so a side is told from a place where it isn't in
/// the time two numbers take to compare, however long it is. Finding a side then takes a step for each place its
/// rarest line is. Compared line by line, a side of 40,000 lines alike, looked for in a text of them with one line
/// different, took 2.3 s in a release build.
pub(crate) struct Positions<'a> {
    lines: &'a [&'a str],
    of_line: HashMap<&'a str, Vec<usize>>,
    hashing: Hashing,
    /// The hash of the first `n` lines, at `n`.
    up_to: Vec<u64>,
}

impl<'a> Positions<'a> {
    pub(crate) fn of(lines: &'a [&'a str]) -> Self {
        let mut of_line: HashMap<&str, Vec<usize>> = HashMap::new();
        for (at, line) in lines.iter().enumerate() {
            of_line.entry(line).or_default().push(at);
        }
        let hashing = Hashing::new(lines.len());
        let mut up_to = Vec::with_capacity(lines.len() + 1);
        up_to.push(0);
        for line in lines {
            up_to.push(hashing.then(up_to[up_to.len() - 1], line));
        }
        Self { lines, of_line, hashing, up_to }
    }

    /// Where `side`, one side of `hunk`, starts at or after line `from`, at most twice, since a second says enough.
    pub(crate) fn of_side(&self, hunk: &Hunk, side: &[&str], from: usize) -> Vec<usize> {
        let at_the_end = self.lines.len().checked_sub(side.len());
        let hash = side.iter().fold(0, |hash, line| self.hashing.then(hash, line));
        let fits = |start: &usize| {
            *start >= from
                && start.checked_add(side.len()).is_some_and(|end| end <= self.lines.len())
                && self.run(*start, side.len()) == hash
                && self.lines[*start..*start + side.len()] == *side
                && (!hunk.ends_the_text() || Some(*start) == at_the_end)
        };
        if hunk.starts_the_text() {
            return [0].into_iter().filter(fits).collect();
        }
        if hunk.ends_the_text() {
            return at_the_end.into_iter().filter(fits).collect();
        }
        // From where its rarest line is, so a line the text has everywhere, such as `}`, doesn't make every line a
        // place to look. A side with no lines has none after the hunk's changes, so the hunk ends the text, as above.
        let places = side.iter().map(|line| self.places(line));
        let Some((offset, rarest)) = places.enumerate().min_by_key(|(_, at)| at.len()) else {
            return Vec::new();
        };
        rarest.iter().filter_map(|place| place.checked_sub(offset)).filter(fits).take(2).collect()
    }

    fn places(&self, line: &str) -> &[usize] {
        self.of_line.get(line).map_or(&[], Vec::as_slice)
    }

    /// The hash of the `length` lines from `start`, which are in the text.
    fn run(&self, start: usize, length: usize) -> u64 {
        let before = mul(self.up_to[start], self.hashing.powers[length]);
        (self.up_to[start + length] + PRIME - before) % PRIME
    }
}

/// Lines hashed as the digits of a number in a base chosen at random, modulo a prime, so no text can be written whose
/// runs of lines hash alike. Two that do anyway are told apart by their lines.
struct Hashing {
    lines: RandomState,
    base: u64,
    /// The base to each power up to the text's length.
    powers: Vec<u64>,
}

const PRIME: u64 = (1 << 61) - 1;

impl Hashing {
    fn new(lines: usize) -> Self {
        let lines_state = RandomState::new();
        let base = RandomState::new().hash_one(()) % (PRIME - 2) + 2;
        let mut powers = Vec::with_capacity(lines + 1);
        powers.push(1);
        for _ in 0..lines {
            powers.push(mul(powers[powers.len() - 1], base));
        }
        Self { lines: lines_state, base, powers }
    }

    /// The hash of a run of lines, given the hash of the run without its last, `line`.
    fn then(&self, hash: u64, line: &str) -> u64 {
        (mul(hash, self.base) + self.lines.hash_one(line) % PRIME) % PRIME
    }
}

fn mul(a: u64, b: u64) -> u64 {
    // Below 2^122, and the rest below `PRIME`, so neither overflows.
    u64::try_from(u128::from(a) * u128::from(b) % u128::from(PRIME)).unwrap_or_default()
}

/// `lines` with each span, in order and apart, replaced by its lines.
fn replaced(lines: &[&str], spans: Vec<(Range<usize>, Vec<&str>)>) -> String {
    let mut text = String::new();
    let mut kept = 0;
    for (span, with) in spans {
        text.extend(lines[kept..span.start].iter().copied());
        text.extend(with);
        kept = span.end;
    }
    text.extend(lines[kept..].iter().copied());
    text
}
