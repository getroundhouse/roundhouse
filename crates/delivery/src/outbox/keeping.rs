use std::collections::{BTreeMap, VecDeque};

use crate::stamp::{Number, Numbering, Stamp};

/// What one end sends the other, each message numbered, and kept until it's finished with: until the other end says
/// it has it, or, for one that asks for an answer, until the answer comes. A connection carries on after what the
/// other end has, in order, so a message is written again only on a later connection, and the other end's
/// [`Inbox`](crate::Inbox) drops one it had after all.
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
    /// The messages the other end isn't known to have, oldest first, each written again on a new connection.
    untaken: VecDeque<Untaken<M>>,
    /// The messages the other end has, whose answers haven't come. Each is before every one that's untaken.
    unanswered: BTreeMap<Number, M>,
    /// The number of the last message written on the connection there is now, or that the other end had as it
    /// started. `None` with no connection.
    written: Option<Number>,
    /// The highest number written on any connection. The other end can't have a message after it.
    ever_written: Number,
}

#[derive(Debug)]
struct Untaken<M> {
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
    /// [`Outbox::answered`]. So what was asked is known, whoever is there when the answer comes.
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
    /// It can't be taken back: the other end has it, or it's finished with, or it's not one of this outbox's. One
    /// that waits for its answer still does.
    NotKept,
}

impl<M> Outbox<M> {
    /// One that has sent nothing, whose numbers are in `numbering`.
    pub fn new(numbering: Numbering) -> Self {
        Self {
            numbering,
            numbered: Number::BEFORE_FIRST,
            untaken: VecDeque::new(),
            unanswered: BTreeMap::new(),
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
        let untaken = unsettled.into_iter().map(|(number, message, until)| Untaken { number, message, until });
        let mut untaken: Vec<Untaken<M>> = untaken.collect();
        untaken.sort_by_key(|kept| kept.number);
        let numbered = untaken.last().map_or(numbered, |last| numbered.max(last.number));
        Self { untaken: untaken.into(), numbered, ever_written: numbered, ..Self::new(numbering) }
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
        self.untaken.push_back(Untaken { number: stamp.number, message, until });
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
        self.untaken.push_back(Untaken { number: stamp.number, message, until });
        Ok(stamp)
    }

    /// A connection has started, and the other end's inbox says it got as far as `reached`, or nowhere. What it has
    /// isn't written again, and the rest is, from there. What it says of another numbering says nothing of this one.
    pub fn connected(&mut self, reached: Option<Stamp>) {
        let through = self.in_this_numbering(reached).unwrap_or(Number::BEFORE_FIRST);
        self.taken_through(through);
        self.written = Some(through);
    }

    /// The connection has ended. What was written on it and isn't known to have arrived is written on the next.
    pub fn disconnected(&mut self) {
        self.written = None;
    }

    /// The next message to write on the connection, oldest first, or `None` if there's none yet, or no connection.
    /// Each is given once to a connection.
    pub fn next_to_write(&mut self) -> Option<(Stamp, &M)> {
        let written = self.written?;
        let at = self.untaken.partition_point(|kept| kept.number <= written);
        let next = self.untaken.get(at)?;
        self.written = Some(next.number);
        self.ever_written = self.ever_written.max(next.number);
        Some((Stamp { numbering: self.numbering, number: next.number }, &next.message))
    }

    /// The other end says it got as far as `reached`. Everything up to there isn't written again. What was only told
    /// is finished with, and what asks for an answer now waits for it.
    pub fn taken(&mut self, reached: Stamp) {
        if let Some(through) = self.in_this_numbering(Some(reached)) {
            self.taken_through(through);
        }
    }

    /// The answer has come to the message sent as `stamp`, which is finished with: the message, once, for whoever
    /// finishes what it asked. `None` for an answer that came before, for a message that asked for none, and for one
    /// of another numbering, which an earlier outbox sent and this one knows nothing of.
    pub fn answered(&mut self, stamp: Stamp) -> Option<M> {
        if stamp.numbering != self.numbering {
            return None;
        }
        if let Some(message) = self.unanswered.remove(&stamp.number) {
            return Some(message);
        }
        // The answer can come before the word that the message was taken, which comes another way.
        let at = self.untaken.binary_search_by_key(&stamp.number, |kept| kept.number).ok()?;
        let asks = self.untaken.get(at).is_some_and(|kept| kept.until == Until::Answered);
        if asks { self.untaken.remove(at).map(|kept| kept.message) } else { None }
    }

    /// Takes back the message sent as `stamp`, so it isn't written again, and says whether the other end can have it.
    pub fn withdraw(&mut self, stamp: Stamp) -> Withdrawn<M> {
        if stamp.numbering != self.numbering {
            return Withdrawn::NotKept;
        }
        let Ok(at) = self.untaken.binary_search_by_key(&stamp.number, |kept| kept.number) else {
            return Withdrawn::NotKept;
        };
        let Some(kept) = self.untaken.remove(at) else { return Withdrawn::NotKept };
        if kept.number > self.ever_written {
            Withdrawn::Unsent(kept.message)
        } else {
            Withdrawn::MaybeTaken(kept.message)
        }
    }

    /// Each message that isn't finished with, oldest first, which is what a record of this outbox holds.
    pub fn unsettled(&self) -> impl Iterator<Item = (Stamp, &M, Until)> {
        let numbering = self.numbering;
        let stamp = move |number: Number| Stamp { numbering, number };
        let unanswered =
            self.unanswered.iter().map(move |(number, message)| (stamp(*number), message, Until::Answered));
        unanswered.chain(self.untaken.iter().map(move |kept| (stamp(kept.number), &kept.message, kept.until)))
    }

    /// The other end is gone for good, with whatever it had: everything that wasn't finished with, oldest first, for
    /// whoever sent each to give up on. Nothing is kept of them, and none is written to whatever takes its place.
    pub fn gone(&mut self) -> Vec<(Stamp, M, Until)> {
        let numbering = self.numbering;
        let stamp = move |number: Number| Stamp { numbering, number };
        let unanswered = std::mem::take(&mut self.unanswered).into_iter();
        let unanswered = unanswered.map(|(number, message)| (stamp(number), message, Until::Answered));
        let untaken = std::mem::take(&mut self.untaken).into_iter();
        unanswered.chain(untaken.map(|kept| (stamp(kept.number), kept.message, kept.until))).collect()
    }

    fn stamp_next(&mut self) -> Stamp {
        self.numbered = self.numbered.next();
        Stamp { numbering: self.numbering, number: self.numbered }
    }

    fn in_this_numbering(&self, reached: Option<Stamp>) -> Option<Number> {
        reached.filter(|reached| reached.numbering == self.numbering).map(|reached| reached.number)
    }

    fn taken_through(&mut self, through: Number) {
        while self.untaken.front().is_some_and(|kept| kept.number <= through) {
            let Some(kept) = self.untaken.pop_front() else { return };
            if kept.until == Until::Answered {
                self.unanswered.insert(kept.number, kept.message);
            }
        }
    }
}
