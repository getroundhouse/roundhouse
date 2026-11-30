//! What an outbox marks each message with, so the other end can tell one it has had from one it hasn't.

/// A message's place in what one outbox sends. The first is 1 and each is higher than the one before, so 0 is before
/// the first, where no message is, such as how far an inbox that has taken nothing has got. Numbers can skip one,
/// since a message that was never recorded, or was withdrawn, leaves a gap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Number(u64);

impl Number {
    pub const BEFORE_FIRST: Self = Self(0);
    pub const FIRST: Self = Self(1);

    /// The number that crossed a connection as `number`.
    pub const fn new(number: u64) -> Self {
        Self(number)
    }

    /// As it crosses a connection, or goes in a record.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The number after this one. Nothing sends enough messages to reach the last one a `u64` holds, and one that did
    /// would stay on it.
    #[must_use]
    pub const fn next(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// The number before this one, or [`Number::BEFORE_FIRST`] if this is that.
    #[must_use]
    pub(crate) const fn before(self) -> Self {
        Self(self.0.saturating_sub(1))
    }
}

/// Which life of an outbox a number is from. An outbox made again from a record of what it kept carries on in the
/// numbering it had, and one that starts with nothing has another, since its numbers start again and would otherwise
/// be taken for the earlier ones. Whoever makes the outbox chooses it, and only has to choose one it hasn't used with
/// the same other end before, as a time or a count that's kept does. Given one it had before, the other end takes the
/// new life's messages for ones it has had, and drops them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Numbering(u64);

impl Numbering {
    pub const fn new(numbering: u64) -> Self {
        Self(numbering)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// What an outbox marks a message with: which numbering it's from, and its number in it. It crosses the connection
/// with the message, and an answer to the message names it, so an answer kept through a restart can't be taken for
/// the answer to another message with the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub numbering: Numbering,
    pub number: Number,
}
