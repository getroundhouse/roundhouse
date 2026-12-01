use std::ops::Range;

use protocol::event::SessionEvent;
use protocol::model::Place;

/// Its place among the events from one agent or subagent. The first is 1, with no gaps, and 0 is before the
/// first, where no event is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position(u64);

impl Position {
    pub(crate) const fn of_place(place: Place) -> Self {
        Self(place.get())
    }

    pub fn of(event: &SessionEvent) -> Self {
        Self::of_place(event.place)
    }

    pub(crate) const fn place(self) -> Place {
        Place::new(self.0)
    }

    pub fn row(self) -> Option<usize> {
        // Every position fits in a row on the 64-bit targets the product builds for.
        usize::try_from(self.0.checked_sub(1)?).ok()
    }

    pub fn of_row(row: usize) -> Self {
        // A `usize` is never wider than a `u64` on a target Rust builds for, so only `usize::MAX`, a row no log has,
        // saturates.
        Self(u64::try_from(row).unwrap_or(u64::MAX).saturating_add(1))
    }

    pub fn of_rows(rows: Range<usize>) -> Range<Self> {
        Self::of_row(rows.start)..Self::of_row(rows.end)
    }

    #[must_use]
    pub fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;

    #[test]
    fn nothing_is_at_0_and_the_first_event_is_in_the_first_row() {
        let first = Position::of_place(Place::FIRST);

        assert_eq!(Position::default().row(), None);
        assert_eq!(first.row(), Some(0));
        assert_eq!(Position::of_row(0), first);
        assert_eq!(Position::default().next(), first, "and comes after 0");
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn a_row_s_position_is_in_that_row_and_the_next_is_in_the_next(row in 0..usize::MAX - 1) {
            let position = Position::of_row(row);

            prop_assert_eq!(position.row(), Some(row));
            prop_assert_eq!(position.next(), Position::of_row(row + 1));
        }
    }
}
