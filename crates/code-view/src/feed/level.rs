//! Two sides' lines kept level where long lines wrap. With no line wrapped, a host's feeds already are: a line is one
//! row, and each side has a filler row or a drawn one beside whatever the other has that it hasn't. So the rows pair
//! off by how far down they'd be then, and each pair is made as tall as the taller of the two.

use super::between::Heights;
use super::{At, Between, Feed, Height, Rows};

/// One side of two: what's beside its lines, how many lines it has, and how many rows each takes as it's wrapped.
pub(crate) struct Wrapped<'a> {
    pub(crate) feed: &'a Feed,
    pub(crate) lines: usize,
    pub(crate) rows: &'a dyn Fn(usize) -> usize,
}

/// A side's blank rows, in the order they're in down the side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Blank {
    /// The feed's rows between lines at `ix`, which for filler are as many as the lines they stand in for take.
    Between { ix: usize, rows: usize },
    /// Rows straight under a line that takes fewer than the line beside it.
    Under { line: usize, rows: usize },
}

/// How many rows a feed's rows between lines take as the feed has them.
pub(crate) fn rows_of(rows: Rows, heights: &Heights) -> usize {
    match rows {
        Rows::Drawn { key, height: Height::Content } => heights.of(key),
        Rows::Drawn { height: Height::Lines(rows), .. } | Rows::Filler(rows) => rows,
    }
}

/// `own`'s blank rows as its feed has them, where no other side's lines wrap beside it.
pub(crate) fn unlevelled(own: &Feed, heights: &Heights) -> Vec<Blank> {
    let blank = |(ix, between): (usize, &Between)| Blank::Between { ix, rows: rows_of(between.rows, heights) };
    own.between.iter().enumerate().map(blank).collect()
}

/// `own`'s blank rows with its lines level with `other`'s. Rows of `own` with nothing beside them, as in feeds that
/// don't pair off, are as the feed has them.
pub(crate) fn levelled(own: &Wrapped<'_>, other: &Wrapped<'_>, heights: &Heights) -> Vec<Blank> {
    // The line at each of the other side's rows, as they'd be with no line wrapped, and none at a blank row.
    let mut beside = Vec::with_capacity(other.lines);
    each_run(other, heights, |run| match run {
        Run::Line(line) => beside.push(Some(line)),
        Run::Blank { rows, .. } => beside.extend(std::iter::repeat_n(None, rows)),
    });
    // How many rows the line at a row takes, and none where there's no line.
    let beside = |row: usize| beside.get(row).copied().flatten().map_or(0, |line| (other.rows)(line).max(1));
    let mut blanks = Vec::with_capacity(own.feed.between.len());
    let (mut row, mut reached) = (0, 0);
    each_run(own, heights, |run| match run {
        Run::Line(line) => {
            let (taken, level) = ((own.rows)(line).max(1), beside(row));
            if level > taken {
                blanks.push(Blank::Under { line, rows: level - taken });
            }
            row += 1;
        }
        Run::Blank { ix, rows, filler } => {
            let level = if filler { (row..row + rows).map(|row| beside(row).max(1)).sum() } else { rows };
            blanks.push(Blank::Between { ix, rows: level });
            row += rows;
            reached += 1;
        }
    });
    // What the walk didn't reach is beside no line the side has, so the editor shows none of it.
    blanks.extend(unlevelled(own.feed, heights).into_iter().skip(reached));
    blanks
}

/// A run of rows as they'd be with no line wrapped: a line, which is one, or blank rows from the feed.
enum Run {
    Line(usize),
    Blank { ix: usize, rows: usize, filler: bool },
}

/// Calls `each` with a side's runs down its lines: the rows above each line, the line, then the rows below it.
fn each_run(side: &Wrapped<'_>, heights: &Heights, mut each: impl FnMut(Run)) {
    let mut between = side.feed.between.iter().enumerate().peekable();
    for line in 0..side.lines {
        for at in [At::Above(line), At::Below(line)] {
            if at == At::Below(line) {
                each(Run::Line(line));
            }
            while let Some((ix, between)) = between.next_if(|(_, between)| between.at == at) {
                let filler = matches!(between.rows, Rows::Filler(_));
                each(Run::Blank { ix, rows: rows_of(between.rows, heights), filler });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;

    /// A row of two sides as a host pairs them: a line on each, a line on one with filler beside it, or a row it
    /// draws across both, some lines tall.
    #[derive(Clone, Copy, Debug)]
    enum Paired {
        Both,
        Old,
        New,
        Drawn(usize),
    }

    /// One side's feed and how many lines it has, made row by row as a diff makes its columns.
    #[derive(Default)]
    struct Column {
        between: Vec<Between>,
        lines: usize,
        before: Vec<Rows>,
    }

    impl Column {
        fn line(&mut self) -> usize {
            if self.lines == 0 {
                self.between.extend(self.before.drain(..).map(|rows| Between { at: At::Above(0), rows }));
            }
            self.lines += 1;
            self.lines - 1
        }

        fn rows(&mut self, rows: Rows) {
            match self.lines.checked_sub(1) {
                Some(last) => self.between.push(Between { at: At::Below(last), rows }),
                None => self.before.push(rows),
            }
        }

        fn feed(&self) -> Feed {
            Feed { between: self.between.clone(), ..Feed::default() }
        }
    }

    /// The two sides of `rows`, and the lines that are paired, by their line on each side.
    fn columns(rows: &[Paired]) -> ([Column; 2], Vec<(usize, usize)>) {
        let mut sides = [Column::default(), Column::default()];
        let mut pairs = Vec::new();
        // Each side has a line, as an editor always does.
        for (key, row) in rows.iter().chain([&Paired::Both]).enumerate() {
            match row {
                Paired::Both => pairs.push((sides[0].line(), sides[1].line())),
                Paired::Old => {
                    sides[0].line();
                    sides[1].rows(Rows::Filler(1));
                }
                Paired::New => {
                    sides[0].rows(Rows::Filler(1));
                    sides[1].line();
                }
                Paired::Drawn(lines) => {
                    for side in &mut sides {
                        side.rows(Rows::Drawn { key: key as u64, height: Height::Lines(*lines) });
                    }
                }
            }
        }
        (sides, pairs)
    }

    /// The row each line starts at, and how many rows there are, given a side's blank rows.
    fn tops(side: &Wrapped<'_>, blanks: &[Blank]) -> (Vec<usize>, usize) {
        let mut above = vec![0; side.lines];
        let mut below = vec![0; side.lines];
        for blank in blanks {
            match *blank {
                Blank::Under { line, rows } => below[line] += rows,
                Blank::Between { ix, rows } => match side.feed.between[ix].at {
                    At::Above(line) => above[line] += rows,
                    At::Below(line) => below[line] += rows,
                },
            }
        }
        let mut row = 0;
        let tops = (0..side.lines).map(|line| {
            let top = row + above[line];
            row = top + (side.rows)(line) + below[line];
            top
        });
        (tops.collect(), row)
    }

    fn paired() -> impl Strategy<Value = Vec<Paired>> {
        let row = prop_oneof![
            4 => Just(Paired::Both),
            2 => Just(Paired::Old),
            2 => Just(Paired::New),
            1 => (1..4_usize).prop_map(Paired::Drawn),
        ];
        proptest::collection::vec(row, 0..24)
    }

    fn any_feed() -> impl Strategy<Value = (Feed, usize)> {
        let at =
            (any::<bool>(), 0..8_usize).prop_map(|(above, line)| if above { At::Above(line) } else { At::Below(line) });
        let rows = prop_oneof![
            (0..4_usize).prop_map(Rows::Filler),
            (0..4_u64, 0..4_usize).prop_map(|(key, lines)| Rows::Drawn { key, height: Height::Lines(lines) }),
            (0..4_u64).prop_map(|key| Rows::Drawn { key, height: Height::Content }),
        ];
        let between = proptest::collection::vec((at, rows).prop_map(|(at, rows)| Between { at, rows }), 0..12);
        (between, 0..6_usize).prop_map(|(between, lines)| (Feed { between, ..Feed::default() }, lines))
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        /// However each line wraps, lines a host pairs start at the same row on both sides, and the sides are as
        /// many rows long.
        #[test]
        fn paired_lines_are_level_however_each_side_wraps(
            rows in paired(),
            wraps in proptest::collection::vec(1..5_usize, 64),
        ) {
            let (sides, pairs) = columns(&rows);
            let feeds = [sides[0].feed(), sides[1].feed()];
            let old_rows = |line: usize| wraps[line];
            let new_rows = |line: usize| wraps[32 + line];
            let old = Wrapped { feed: &feeds[0], lines: sides[0].lines, rows: &old_rows };
            let new = Wrapped { feed: &feeds[1], lines: sides[1].lines, rows: &new_rows };
            let heights = Heights::default();

            let (old_tops, old_length) = tops(&old, &levelled(&old, &new, &heights));
            let (new_tops, new_length) = tops(&new, &levelled(&new, &old, &heights));

            for (old_line, new_line) in pairs {
                prop_assert_eq!(old_tops[old_line], new_tops[new_line], "lines {} and {}", old_line, new_line);
            }
            prop_assert_eq!(old_length, new_length);
        }

        /// Feeds that don't pair off, as while one side's is put in before the other's, still give each of a side's
        /// rows between lines once, and rows under only lines the side has.
        #[test]
        fn feeds_that_don_t_pair_off_keep_every_row_between_lines(
            (own_feed, own_lines) in any_feed(),
            (other_feed, other_lines) in any_feed(),
            wraps in proptest::collection::vec(0..5_usize, 16),
        ) {
            let rows = |line: usize| wraps[line];
            let own = Wrapped { feed: &own_feed, lines: own_lines, rows: &rows };
            let other = Wrapped { feed: &other_feed, lines: other_lines, rows: &rows };

            let blanks = levelled(&own, &other, &Heights::default());

            let mut between: Vec<usize> = blanks.iter().filter_map(|blank| match blank {
                Blank::Between { ix, .. } => Some(*ix),
                Blank::Under { .. } => None,
            }).collect();
            between.sort_unstable();
            prop_assert_eq!(between, (0..own_feed.between.len()).collect::<Vec<_>>());
            for blank in blanks {
                if let Blank::Under { line, .. } = blank {
                    prop_assert!(line < own_lines);
                }
            }
        }
    }

    /// A line that takes fewer rows than the one beside it has the rest straight under it, before the rows its feed
    /// keeps below it, and filler is as many rows as the lines it stands in for take.
    #[test]
    fn a_shorter_line_s_rows_are_straight_under_it_and_filler_grows_with_the_lines_beside_it() {
        let drawn = Rows::Drawn { key: 1, height: Height::Lines(2) };
        let old = Feed { between: vec![Between { at: At::Below(0), rows: drawn }], ..Feed::default() };
        let new = Feed {
            between: vec![
                Between { at: At::Below(0), rows: drawn },
                Between { at: At::Below(0), rows: Rows::Filler(2) },
            ],
            ..Feed::default()
        };
        let (old_rows, new_rows) = (|line: usize| [3, 2, 4][line], |_: usize| 1);
        let old = Wrapped { feed: &old, lines: 3, rows: &old_rows };
        let new = Wrapped { feed: &new, lines: 1, rows: &new_rows };
        let heights = Heights::default();

        assert_eq!(levelled(&old, &new, &heights), [Blank::Between { ix: 0, rows: 2 }]);
        assert_eq!(
            levelled(&new, &old, &heights),
            [Blank::Under { line: 0, rows: 2 }, Blank::Between { ix: 0, rows: 2 }, Blank::Between { ix: 1, rows: 6 }]
        );
    }
}
