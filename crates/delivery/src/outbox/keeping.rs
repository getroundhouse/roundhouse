use std::collections::VecDeque;

use crate::stamp::{Number, Numbering, Stamp};

/// What one end sends the other, each message numbered, and kept until it's finished with: until the other end says
/// it has it, or, for one that asks for an answer, until the answer comes. A connection carries on after what the
/// other end has, in order, and is given again whatever still waits for its answer. So a message is written again
/// only on a later connection, and the other end's [`Inbox`](crate::Inbox) drops one it had after all.
///
/// It holds nothing of the connection itself. Whoever has the connection tells it when one starts and ends, writes
/// what [`Outbox::next_to_write`] gives, and passes on what the other end says. It's kept in memory: to outlast its
/// process, each message goes on a record before it can be written, with [`Outbox::send_recorded`], stays there until
/// it's finished with, and [`Outbox::resumed`] makes the outbox again from that record.
#[derive(Debug)]
pub struct Outbox<M> {
    numbering: Numbering,
    /// The number the last message was given.
    numbered: Number,
    /// The messages that aren't finished with, oldest first, each written again on a new connection.
    kept: VecDeque<Kept<M>>,
    /// The number of the last message written on the connection there is now. `None` with no connection.
    written: Option<Number>,
    /// The highest number written on any connection. The other end can't have a message after it.
    ever_written: Number,
}

#[derive(Debug)]
struct Kept<M> {
    number: Number,
    message: M,
    until: Until,
}

/// When an outbox is finished with a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until {
    /// Once the other end says it has it, as for something only told.
    Taken,
    /// Once its answer comes: a message the other end sends back that names its stamp, given to
    /// [`Outbox::answered`]. Until then each new connection is given it again, whether or not the other end said it
    /// has it. So an end that took it, and then started again with nothing before it answered, is asked again, and
    /// one still at work on it drops the repeat.
    Answered,
}

/// What became of a message that was withdrawn.
#[derive(Debug, PartialEq, Eq)]
pub enum Withdrawn<M> {
    /// It was never written on a connection, so the other end doesn't have it and never will.
    Unsent(M),
    /// It was written on a connection, so the other end may have it. It won't be written again, and no answer to it
    /// is waited for.
    MaybeTaken(M),
    /// There's nothing to take back: it's finished with, or it's not one of this outbox's.
    NotKept,
}

impl<M> Outbox<M> {
    /// One that has sent nothing, whose numbers are in `numbering`.
    pub fn new(numbering: Numbering) -> Self {
        Self {
            numbering,
            numbered: Number::BEFORE_FIRST,
            kept: VecDeque::new(),
            written: None,
            ever_written: Number::BEFORE_FIRST,
        }
    }

    /// One made again from the record an earlier process kept of it: the last number it gave, and each message it
    /// wasn't finished with, as [`Outbox::unsettled`] gives them. Any of them may have been written before, so each is
    /// written again unless the other end says it has it, and withdrawing one can't say it wasn't.
    ///
    /// `numbered` is recorded apart from the messages, since a message finished with leaves the record, and its
    /// number mustn't be given again.
    pub fn resumed(
        numbering: Numbering,
        numbered: Number,
        unsettled: impl IntoIterator<Item = (Number, M, Until)>,
    ) -> Self {
        let kept = unsettled.into_iter().map(|(number, message, until)| Kept { number, message, until });
        let mut kept: Vec<Kept<M>> = kept.collect();
        kept.sort_by_key(|kept| kept.number);
        let numbered = kept.last().map_or(numbered, |last| numbered.max(last.number));
        Self { kept: kept.into(), numbered, ever_written: numbered, ..Self::new(numbering) }
    }

    pub fn numbering(&self) -> Numbering {
        self.numbering
    }

    /// The last number given, which a record of this outbox holds, so one made again from it gives none twice.
    pub fn numbered(&self) -> Number {
        self.numbered
    }

    /// Numbers `message` and keeps it, to be written after everything sent before it.
    pub fn send(&mut self, message: M, until: Until) -> Stamp {
        let stamp = self.stamp_next();
        self.kept.push_back(Kept { number: stamp.number, message, until });
        stamp
    }

    /// Numbers `message`, has `record` put it on a record under its stamp, and only then keeps it to be written. So
    /// nothing reaches the other end that a process starting again wouldn't know it had sent. A message `record`
    /// refuses is never written, and its number is skipped.
    ///
    /// `record` runs before this returns, so messages are recorded in the order they're numbered.
    pub fn send_recorded<E>(
        &mut self,
        message: M,
        until: Until,
        record: impl FnOnce(Stamp, &M) -> Result<(), E>,
    ) -> Result<Stamp, E> {
        let stamp = self.stamp_next();
        record(stamp, &message)?;
        self.kept.push_back(Kept { number: stamp.number, message, until });
        Ok(stamp)
    }

    /// A connection has started, and the other end's inbox says it got as far as `reached`, or nowhere. What was only
    /// told up to there is finished with, and everything else is written again, oldest first. What it says of another
    /// numbering says nothing of this one.
    pub fn connected(&mut self, reached: Option<Stamp>) {
        if let Some(through) = self.in_this_numbering(reached) {
            self.finished_through(through);
        }
        self.written = Some(Number::BEFORE_FIRST);
    }

    /// The connection has ended. What was written on it and isn't known to have arrived is written on the next.
    pub fn disconnected(&mut self) {
        self.written = None;
    }

    /// The next message to write on the connection, oldest first, or `None` if there's none yet, or no connection.
    /// Each is given once to a connection.
    pub fn next_to_write(&mut self) -> Option<(Stamp, &M)> {
        let written = self.written?;
        let at = self.kept.partition_point(|kept| kept.number <= written);
        let next = self.kept.get(at)?;
        self.written = Some(next.number);
        self.ever_written = self.ever_written.max(next.number);
        Some((Stamp { numbering: self.numbering, number: next.number }, &next.message))
    }

    /// The message sent as `stamp`, which is being written now on the connection there is, if it's still kept. For
    /// whoever orders what it writes itself, among whatever else its connection carries, where
    /// [`Outbox::next_to_write`] gives the oldest first.
    pub fn writing(&mut self, stamp: Stamp) -> Option<&M> {
        let at = self.place_of(stamp)?;
        self.ever_written = self.ever_written.max(stamp.number);
        self.kept.get(at).map(|kept| &kept.message)
    }

    /// The other end says it got as far as `reached`. What was only told up to there is finished with. What asks for
    /// an answer waits for it.
    pub fn taken(&mut self, reached: Stamp) {
        if let Some(through) = self.in_this_numbering(Some(reached)) {
            self.finished_through(through);
        }
    }

    /// The answer has come to the message sent as `stamp`, which is finished with: the message, once, for whoever
    /// finishes what it asked. `None` for an answer that came before, for a message that asked for none, and for one
    /// of another numbering, which an earlier outbox sent and this one knows nothing of.
    pub fn answered(&mut self, stamp: Stamp) -> Option<M> {
        let at = self.place_of(stamp)?;
        self.kept.get(at).filter(|kept| kept.until == Until::Answered)?;
        self.kept.remove(at).map(|kept| kept.message)
    }

    /// Takes back the message sent as `stamp`, so it isn't written again and no answer to it is waited for, and says
    /// whether the other end can have it.
    pub fn withdraw(&mut self, stamp: Stamp) -> Withdrawn<M> {
        let Some(kept) = self.place_of(stamp).and_then(|at| self.kept.remove(at)) else { return Withdrawn::NotKept };
        if kept.number > self.ever_written {
            Withdrawn::Unsent(kept.message)
        } else {
            Withdrawn::MaybeTaken(kept.message)
        }
    }

    /// Each message that isn't finished with, oldest first, which is what a record of this outbox holds.
    pub fn unsettled(&self) -> impl Iterator<Item = (Stamp, &M, Until)> {
        let numbering = self.numbering;
        self.kept.iter().map(move |kept| (Stamp { numbering, number: kept.number }, &kept.message, kept.until))
    }

    /// The other end is gone for good, with whatever it had: everything that wasn't finished with, oldest first, for
    /// whoever sent each to give up on. Nothing is kept of them, and none is written to whatever takes its place.
    pub fn gone(&mut self) -> Vec<(Stamp, M, Until)> {
        let numbering = self.numbering;
        let kept = std::mem::take(&mut self.kept).into_iter();
        kept.map(|kept| (Stamp { numbering, number: kept.number }, kept.message, kept.until)).collect()
    }

    fn stamp_next(&mut self) -> Stamp {
        self.numbered = self.numbered.next();
        Stamp { numbering: self.numbering, number: self.numbered }
    }

    fn in_this_numbering(&self, reached: Option<Stamp>) -> Option<Number> {
        reached.filter(|reached| reached.numbering == self.numbering).map(|reached| reached.number)
    }

    /// Where the message sent as `stamp` is among what's kept, if it is.
    fn place_of(&self, stamp: Stamp) -> Option<usize> {
        if stamp.numbering != self.numbering {
            return None;
        }
        self.kept.binary_search_by_key(&stamp.number, |kept| kept.number).ok()
    }

    fn finished_through(&mut self, through: Number) {
        self.kept.retain(|kept| kept.number > through || kept.until == Until::Answered);
    }
}

impl<M> Withdrawn<M> {
    /// The same, of what `change` makes of the message.
    pub fn map<N>(self, change: impl FnOnce(M) -> N) -> Withdrawn<N> {
        match self {
            Self::Unsent(message) => Withdrawn::Unsent(change(message)),
            Self::MaybeTaken(message) => Withdrawn::MaybeTaken(change(message)),
            Self::NotKept => Withdrawn::NotKept,
        }
    }
}
