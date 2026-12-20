//! The texts the model's checks are run on: random sides of a base, sides that put lines in inside a run the other
//! replaced, and every small text.

use super::model::{Op, Plan, Side, base_of, made};
use crate::hunk::lines;

/// xorshift, so a failing case comes again from its number.
pub(super) struct Rng(pub(super) u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let n = u64::try_from(n).unwrap();
        usize::try_from(self.0 % n).unwrap()
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

/// How a case's lines end: each with a line feed, half the time, each with a CRLF, or either, picked a line at a time.
struct Endings {
    pick: Rng,
    mixed: bool,
    each: &'static str,
}

impl Endings {
    fn of(rng: &mut Rng) -> Endings {
        let (mixed, crlf) = (rng.one_in(4), rng.one_in(3));
        Endings { pick: Rng(rng.0.rotate_left(17) | 1), mixed, each: if crlf { "\r\n" } else { "\n" } }
    }

    fn next(&mut self) -> &'static str {
        match (self.mixed, self.pick.one_in(2)) {
            (true, true) => "\r\n",
            (true, false) => "\n",
            (false, _) => self.each,
        }
    }
}

/// A base of 0 to 11 lines, and now and then up to 51, empty or of one line now and then too, its lines ended alike
/// or mixed, a third of them with no last ending and an eighth ending in a CR. Each side is made of it by taking lines
/// away, replacing them one for one or by more or fewer, and putting lines in, with or without a last ending, and an
/// eighth put in a last line that ends in a CR.
pub(super) fn random_sides(rng: &mut Rng) -> (Side, Side, Side) {
    let n = match rng.below(10) {
        0 => 12 + rng.below(40),
        1 => 0,
        2 => 1,
        _ => rng.below(12),
    };
    let mut endings = Endings::of(rng);
    let base = base_of(n, &mut || endings.next(), !rng.one_in(3), rng.one_in(8));
    let plan = |rng: &mut Rng| Plan {
        put_in: (0..=n).map(|_| if rng.one_in(6) { 1 + rng.below(2) } else { 0 }).collect(),
        ops: (0..n)
            .map(|_| match rng.below(8) {
                0 => Op::Replace(0),
                1 | 2 => Op::Replace(1),
                3 => Op::Replace(2),
                _ => Op::Keep,
            })
            .collect(),
        ended: !rng.one_in(3),
        ends_in_a_cr: rng.one_in(8),
    };
    let (theirs, mine) = (plan(rng), plan(rng));
    let theirs = made(&base, &theirs, false, &mut || endings.next());
    let mine = made(&base, &mine, true, &mut || endings.next());
    (base, theirs, mine)
}

/// What broke `kept_over`: a base of 4 to 12 lines; one side replaces a run of two or more of them by more or fewer
/// lines, or takes it away, and the other puts lines in strictly inside that run. Either may also change the last
/// line, or put lines in after it, and any of the three may have no last ending or end in a CR. Which side does which
/// is chosen too.
pub(super) fn inside_a_replaced_run(rng: &mut Rng) -> (Side, Side, Side) {
    let n = 4 + rng.below(9);
    let mut endings = Endings::of(rng);
    let base = base_of(n, &mut || endings.next(), !rng.one_in(2), rng.one_in(8));
    let start = rng.below(n - 1);
    let end = start + 2 + rng.below(n - start - 1);
    let len = end - start;
    let by = match rng.below(len + 1) {
        by if by == len => len + 1,
        by => by,
    };
    let mut replacing = Plan::keeping(n, !rng.one_in(2));
    replacing.ops[start] = Op::Replace(by);
    for op in &mut replacing.ops[start + 1..end] {
        *op = Op::Replace(0);
    }
    if end < n && rng.one_in(2) {
        replacing.ops[n - 1] = Op::Replace(1 + rng.below(2));
    }
    if rng.one_in(3) {
        replacing.put_in[n] = 1 + rng.below(2);
    }
    let mut putting_in = Plan::keeping(n, !rng.one_in(2));
    for count in &mut putting_in.put_in[start + 1..end] {
        if rng.one_in(2) {
            *count = 1 + rng.below(2);
        }
    }
    if putting_in.put_in[start + 1..end].iter().all(|&count| count == 0) {
        putting_in.put_in[start + 1] = 1;
    }
    if rng.one_in(2) {
        putting_in.ops[n - 1] = Op::Replace(1 + rng.below(2));
    }
    if rng.one_in(3) {
        putting_in.put_in[n] = 1 + rng.below(2);
    }
    replacing.ends_in_a_cr = rng.one_in(8);
    putting_in.ends_in_a_cr = rng.one_in(8);
    let (theirs, mine) = if rng.one_in(2) { (replacing, putting_in) } else { (putting_in, replacing) };
    let theirs = made(&base, &theirs, false, &mut || endings.next());
    let mine = made(&base, &mine, true, &mut || endings.next());
    (base, theirs, mine)
}

/// Every text of up to three lines of a few kinds, CRLF among them, every one of up to two with a last line `a` or `c`
/// that has no ending, and every one of up to one with `a\r` or a lone CR, which aren't the lines before a CRLF. Lines
/// repeat, so the diff has choices to make, which no model here second-guesses: only the laws.
pub(super) fn every_small_text() -> Vec<String> {
    let kinds = ["a\n", "b\n", "a\r\n"];
    let mut texts = vec![String::new()];
    let mut grown = vec![String::new()];
    for _ in 0..3 {
        grown = grown.iter().flat_map(|text| kinds.map(|kind| format!("{text}{kind}"))).collect();
        texts.extend(grown.iter().cloned());
    }
    // A last line that ends in a CR follows at most one line, which keeps the set small enough to merge every three.
    let unended: Vec<String> = texts
        .iter()
        .flat_map(|text| {
            match lines(text).len() {
                0 | 1 => ["a", "c", "a\r", "\r"].as_slice(),
                2 => ["a", "c"].as_slice(),
                _ => [].as_slice(),
            }
            .iter()
            .map(move |last| format!("{text}{last}"))
        })
        .collect();
    texts.extend(unended);
    texts
}
