use serde::{Deserialize, Serialize};

macro_rules! counters {
    ($($(#[$meta:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$meta])*
        #[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[serde(transparent)]
        pub struct $name(u64);

        impl $name {
            pub const fn new(value: u64) -> Self {
                Self(value)
            }

            pub const fn get(self) -> u64 {
                self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}

counters!(
    /// A record's revision, taken from one counter per hub that every record shares, so a copy at a higher one
    /// replaces one at a lower. 0 is no record's.
    #[derive(Default)]
    #[rrpc::message(transparent)]
    Rev,
    /// One launch of an agent. It never repeats, even across hub restarts, and a later launch has a higher one.
    #[rrpc::message(transparent)]
    RunId,
    /// An event's position in its session's log, from 1 with no gaps. A bound that reaches no event yet is 0 rather
    /// than `None`, and any other seq that may name no event is an `Option`.
    #[derive(Default)]
    #[rrpc::message(transparent)]
    Seq,
    /// An event's place among the events from the same agent or subagent in its session, from 1 with no gaps.
    #[derive(Default)]
    #[rrpc::message(transparent)]
    Place,
);

macro_rules! log_positions {
    ($($name:ident),+ $(,)?) => {$(
        impl $name {
            pub const FIRST: Self = Self(1);

            #[must_use]
            pub const fn next(self) -> Self {
                Self(self.0.saturating_add(1))
            }
        }
    )+};
}

log_positions!(Seq, Place);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_event_comes_after_0_and_each_after_the_one_before() {
        assert_eq!((Seq::default().next(), Seq::FIRST.next()), (Seq::FIRST, Seq::new(2)));
        assert_eq!((Place::default().next(), Place::FIRST.next()), (Place::FIRST, Place::new(2)));
        assert_eq!(Seq::new(u64::MAX).next(), Seq::new(u64::MAX), "the last stays the last");
        assert_eq!(Place::new(u64::MAX).next(), Place::new(u64::MAX), "for a place too");
    }
}
