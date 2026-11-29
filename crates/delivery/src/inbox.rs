//! The receiving end: which of an outbox's messages it has had.

use std::collections::BTreeSet;

use crate::stamp::{Number, Numbering, Stamp};

/// What one end has taken of what the other's [`Outbox`](crate::Outbox) sends, so it takes each message once, however
/// often a dropped connection has it written again.
///
/// Taking a message and being done with it are apart, since several can be under way at once, and the outbox is told
/// only of what's done with: [`Inbox::reached`] is how far that is with none skipped. To outlast its process, what it
/// reached goes on a record in the same write as what handling the message recorded, and [`Inbox::resumed`] makes it
/// again from there. Whatever it took after that is written again and taken again.
///
/// So an end that starts again, and is done with messages out of order, has an inbox for each line of work that's done
/// with its own in order, each on that line's record, and gives a message to its line's inbox after the connection's.
/// The connection's inbox is then kept in memory only: started again it takes everything again, and each line drops
/// what it had.
///
/// It goes by the numbering of the last message it took. So nothing an earlier outbox wrote may arrive after the
/// first message of the one that took its place, which whoever has the connection sees to.
#[derive(Debug, Default)]
pub struct Inbox {
    /// The numbering of the outbox it takes from, once it has taken anything.
    numbering: Option<Numbering>,
    /// The number of the last message taken.
    taken: Number,
    /// What's taken and not yet handled.
    under_way: BTreeSet<Number>,
}

impl Inbox {
    /// One that has taken nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// One made again from the record an earlier process kept of how far it had [`reached`](Inbox::reached).
    pub fn resumed(reached: Option<Stamp>) -> Self {
        let Some(reached) = reached else { return Self::new() };
        Self { numbering: Some(reached.numbering), taken: reached.number, under_way: BTreeSet::new() }
    }

    /// Whether the message sent as `stamp` is one it hasn't had, which it now has, and is to handle. A message of a
    /// numbering it hasn't seen is from an outbox that started again with nothing, whose messages are all new.
    pub fn take(&mut self, stamp: Stamp) -> bool {
        if self.numbering != Some(stamp.numbering) {
            *self = Self { numbering: Some(stamp.numbering), ..Self::default() };
        }
        if stamp.number <= self.taken {
            return false;
        }
        self.taken = stamp.number;
        self.under_way.insert(stamp.number);
        true
    }

    /// The message taken as `stamp` is done with: whatever it asked is recorded, or can't be lost any other way.
    pub fn handled(&mut self, stamp: Stamp) {
        if self.numbering == Some(stamp.numbering) {
            self.under_way.remove(&stamp.number);
        }
    }

    /// How far it has got with none skipped: every message up to this one is done with. `None` if that's none. It's
    /// what a record of this inbox holds, and what the other end's outbox is told, as a connection starts and as more
    /// is handled. Recorded first, since the outbox lets go of what it's told.
    pub fn reached(&self) -> Option<Stamp> {
        let numbering = self.numbering?;
        let number = self.under_way.first().map_or(self.taken, |oldest| oldest.before());
        (number > Number::BEFORE_FIRST).then_some(Stamp { numbering, number })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(numbering: u64, number: u64) -> Stamp {
        Stamp { numbering: Numbering::new(numbering), number: Number::new(number) }
    }

    #[test]
    fn a_message_is_taken_once_however_often_it_comes() {
        let mut inbox = Inbox::new();

        let taken: Vec<bool> = [1, 2, 2, 1, 4, 3].map(|number| inbox.take(stamp(7, number))).into();

        assert_eq!(taken, [true, true, false, false, true, false], "and one before the last taken came already");
    }

    #[test]
    fn it_has_reached_as_far_as_everything_is_done_with() {
        let mut inbox = Inbox::new();
        let nothing_taken = inbox.reached();
        for number in 1..=3 {
            inbox.take(stamp(7, number));
        }
        let none_done = inbox.reached();

        inbox.handled(stamp(7, 1));
        inbox.handled(stamp(7, 3));
        let second_under_way = inbox.reached();
        inbox.handled(stamp(7, 2));

        assert_eq!((nothing_taken, none_done), (None, None));
        assert_eq!(second_under_way, Some(stamp(7, 1)), "the third is done, but the second would be skipped");
        assert_eq!(inbox.reached(), Some(stamp(7, 3)));
    }

    #[test]
    fn an_outbox_that_started_again_with_nothing_is_taken_from_the_start() {
        let mut inbox = Inbox::new();
        inbox.take(stamp(7, 5));
        inbox.handled(stamp(7, 5));

        let first_of_the_next = inbox.take(stamp(8, 1));
        inbox.handled(stamp(7, 5));

        assert!(first_of_the_next, "its numbers start again, and aren't the earlier ones");
        assert_eq!(inbox.reached(), None, "what's done with of the earlier numbering says nothing of this one");
    }

    #[test]
    fn one_made_again_from_its_record_takes_what_it_hadnt_done_with() {
        let mut inbox = Inbox::resumed(Some(stamp(7, 2)));

        let taken: Vec<bool> = [1, 2, 3].map(|number| inbox.take(stamp(7, number))).into();

        assert_eq!(taken, [false, false, true]);
        assert_eq!(Inbox::resumed(None).reached(), None);
    }
}
