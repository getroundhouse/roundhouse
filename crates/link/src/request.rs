//! A request, what it's answered with, and how it has to get there.

/// A request one end makes of the other, which names what it's answered with. `Out` is what this end sends, and `In`
/// what it's sent, as its protocol has them.
pub trait Request<Out, In>: Sized {
    type Reply;

    /// It among everything this end sends, as it goes on the wire.
    fn into_message(self) -> Out;

    /// Its reply, read from what came back, which is given back when it's of another kind.
    fn reply(answer: In) -> Result<Self::Reply, In>;
}

/// A request that has to arrive, because it changes something: [`Link::deliver`](crate::Link::deliver) takes it. It's
/// kept until it's answered, across whatever connections that takes, and the other end takes it once for as long as
/// that end runs. An end that starts again with nothing is asked again whatever it hadn't answered, so the request
/// still has to be safe to do twice, as `docs/principles/protocol.md` asks, across the other end starting again.
pub trait MustArrive {}

/// A request that only reads: [`Link::read`](crate::Link::read) takes it. It's for the connection it's made on, fails
/// with it, and is asked again by whoever still wants to know.
pub trait OnlyReads {}

/// Why a request has no reply.
#[derive(Debug, PartialEq, Eq)]
pub enum Failed<In> {
    /// There was no connection to read on, or it dropped before the reply came.
    Lost,
    /// The other end is gone for good, or this end is.
    Gone,
    /// What came back couldn't be read.
    Unread(Unread),
    /// What came back was another kind of answer than the request names.
    Unexpected(In),
}

/// Why a message couldn't be read, as a build that's older than its peer can't read what it doesn't know. Its frame
/// is given all the same, so what it answers ends, and what it asks can be refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread(pub String);
