use crate::stamp::Stamp;

/// What crosses a connection, either way, with `M` whatever the protocol sends. A protocol gives each its own form on
/// the wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame<M> {
    /// The first thing each end writes on a connection: how far it got with what the other sent it.
    Hello { reached: Option<Stamp> },
    /// A message that has to arrive. `asks` says its sender keeps it until its answer comes, and `answers` that it's
    /// the answer to what the other end sent with that stamp.
    Delivered { stamp: Stamp, asks: bool, answers: Option<Stamp>, message: M },
    /// How far the end that writes it has got since.
    Reached(Stamp),
    /// A call that's only for this connection: it's replied to on it, or fails with it.
    Call { id: CallId, message: M },
    /// The reply to the call the other end numbered `id` on this connection.
    Reply { id: CallId, message: M },
    /// Something only said: not kept, and not replied to.
    Said(M),
}

impl<M> Frame<M> {
    /// The same frame carrying what `change` makes of its message, as a protocol does to put one in its own form, or
    /// to read one from it.
    pub fn map<N>(self, change: impl FnOnce(M) -> N) -> Frame<N> {
        match self {
            Self::Hello { reached } => Frame::Hello { reached },
            Self::Delivered { stamp, asks, answers, message } => {
                Frame::Delivered { stamp, asks, answers, message: change(message) }
            }
            Self::Reached(reached) => Frame::Reached(reached),
            Self::Call { id, message } => Frame::Call { id, message: change(message) },
            Self::Reply { id, message } => Frame::Reply { id, message: change(message) },
            Self::Said(message) => Frame::Said(change(message)),
        }
    }
}

/// Which of an end's connections one is. A frame read from an earlier one, or word that an earlier one ended, changes
/// nothing of the one there is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Connection(pub(super) u64);

/// Which of the calls an end made on a connection one is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CallId(u64);

impl CallId {
    pub const fn new(id: u64) -> Self {
        Self(id)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A call the other end made, to reply to with [`End::reply`](super::End::reply).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Called {
    pub(super) connection: Connection,
    pub(super) id: CallId,
}

/// What a frame brought an end, for whoever has it to act on. `W` is whoever waits for an answer or a reply.
#[derive(Debug, PartialEq, Eq)]
pub enum Arrived<Out, In, W> {
    /// A message that had to arrive, which this end hasn't had. One that asks is answered with
    /// [`End::answer`](super::End::answer). One that doesn't is done with by [`End::done`](super::End::done), once
    /// whatever it asked is recorded, or can't be lost any other way.
    Delivered { stamp: Stamp, asks: bool, message: In },
    /// The answer to a message this end asked, with who waited for it.
    Answer { asked: Out, waiter: W, answer: In },
    /// A call that's only for this connection, to reply to.
    Call { call: Called, message: In },
    /// The reply to a call this end made on this connection, with who waited for it.
    Reply { waiter: W, reply: In },
    /// Something the other end only said.
    Said { message: In },
}
