use std::collections::{BTreeMap, VecDeque};

use super::frame::{Arrived, CallId, Called, Connection, Frame};
use crate::inbox::Inbox;
use crate::outbox::{Outbox, Until, Withdrawn};
use crate::stamp::{Numbering, Stamp};

/// One end of a link between two processes: an [`Outbox`] for what it sends that has to arrive, an [`Inbox`] for what
/// the other end sends, and everything else that crosses the same connection, in one order. It outlasts its
/// connections: each is told to it as it starts and ends, and it says what to write on the one there is, and what
/// each frame read from it brought.
///
/// Four kinds of thing cross:
///
/// - **What has to arrive** is kept and written again until the other end has it: [`End::tell`], [`End::ask`], which
///   is kept until its answer comes, and [`End::answer`].
/// - **A call** is only for the connection it's made on, and fails with it: [`End::call`] and [`End::reply`].
/// - **What's only said** isn't kept, and goes nowhere with no connection: [`End::say`].
/// - **What each connection starts with** is given to [`End::connected`]: what's said before anything kept is written
///   again, as a setting the other end needs first is, and what's said after it, as a picture of what the kept
///   messages lead up to is.
///
/// It's kept in memory, so an end that starts again starts with nothing, in a new [`Numbering`]. `W` is whoever waits
/// for an answer or a reply, such as a task to wake.
#[derive(Debug)]
pub struct End<Out, W> {
    outbox: Outbox<Sent<Out, W>>,
    inbox: Inbox,
    /// How many connections it has had.
    connections: u64,
    open: Option<Open<Out>>,
    /// How many calls it has made.
    called: u64,
    /// Who waits for the reply to each call made on the connection there is now.
    calling: BTreeMap<CallId, W>,
}

/// A message that has to arrive, as the outbox keeps it.
#[derive(Debug)]
struct Sent<Out, W> {
    message: Out,
    /// The stamp of what it answers, if it's an answer.
    answers: Option<Stamp>,
    /// Who waits for its answer, if it asks.
    waiter: Option<W>,
}

/// The connection there is now.
#[derive(Debug)]
struct Open<Out> {
    id: Connection,
    said_hello: bool,
    /// Whether the other end has said hello, before which nothing but this end's hello is written.
    greeted: bool,
    /// How far this end last said its inbox had reached.
    told: Option<Stamp>,
    /// What's to be written, in order.
    queue: VecDeque<Queued<Out>>,
}

#[derive(Debug)]
enum Queued<Out> {
    /// The message the outbox keeps under this stamp, if it still does by the time it's this one's turn.
    Kept(Stamp),
    Loose(Frame<Out>),
}

impl<Out, W> End<Out, W> {
    /// One that has sent and taken nothing, whose messages are numbered in `numbering`.
    pub fn new(numbering: Numbering) -> Self {
        Self {
            outbox: Outbox::new(numbering),
            inbox: Inbox::new(),
            connections: 0,
            open: None,
            called: 0,
            calling: BTreeMap::new(),
        }
    }

    /// Sends a message that has to arrive, and asks for no answer. It's kept until the other end says it has it.
    pub fn tell(&mut self, message: Out) -> Stamp {
        self.keep(Sent { message, answers: None, waiter: None }, Until::Taken)
    }

    /// Sends a message that has to arrive and be answered, for which `waiter` waits. It's kept, and each new
    /// connection is given it again, until its answer comes.
    pub fn ask(&mut self, message: Out, waiter: W) -> Stamp {
        self.keep(Sent { message, answers: None, waiter: Some(waiter) }, Until::Answered)
    }

    /// Answers the message that arrived as `to`, which asked. The answer has to arrive too.
    pub fn answer(&mut self, to: Stamp, message: Out) -> Stamp {
        self.keep(Sent { message, answers: Some(to), waiter: None }, Until::Taken)
    }

    /// The message that arrived as `stamp`, which asked for no answer, is done with, so the other end can let go of
    /// it.
    pub fn done(&mut self, stamp: Stamp) {
        self.inbox.handled(stamp);
    }

    /// Takes back the message sent as `stamp`, as [`Outbox::withdraw`] does. Nothing waits for its answer any more.
    pub fn withdraw(&mut self, stamp: Stamp) -> Withdrawn<Out> {
        self.outbox.withdraw(stamp).map(|sent| sent.message)
    }

    /// Makes a call on the connection there is, for whose reply `waiter` waits. With no connection it gives the
    /// waiter back, since nothing will reply.
    pub fn call(&mut self, message: Out, waiter: W) -> Result<CallId, W> {
        let Some(open) = &mut self.open else { return Err(waiter) };
        self.called += 1;
        let id = CallId::new(self.called);
        self.calling.insert(id, waiter);
        open.queue.push_back(Queued::Loose(Frame::Call { id, message }));
        Ok(id)
    }

    /// Replies to a call the other end made. False if the connection it was made on has gone, and the call with it.
    pub fn reply(&mut self, to: Called, message: Out) -> bool {
        self.say_frame(Some(to.connection), Frame::Reply { id: to.id, message })
    }

    /// Says something on the connection there is. False with none, when it goes nowhere.
    pub fn say(&mut self, message: Out) -> bool {
        self.say_frame(None, Frame::Said(message))
    }

    /// Says something only if the connection there is now is still `connection`, as what's only for whoever asked
    /// for it on that one is.
    pub fn say_on(&mut self, connection: Connection, message: Out) -> bool {
        self.say_frame(Some(connection), Frame::Said(message))
    }

    /// The connection there is now.
    pub fn connection(&self) -> Option<Connection> {
        self.open.as_ref().map(|open| open.id)
    }

    /// How many frames wait to be written on the connection there is, for whoever sends to wait for room.
    pub fn queued(&self) -> usize {
        self.open.as_ref().map_or(0, |open| open.queue.len())
    }

    /// How many messages it keeps, which the other end hasn't said it has, or hasn't answered.
    pub fn kept(&self) -> usize {
        self.outbox.unsettled().count()
    }

    /// A connection has started, in place of any there was: the connection, and who waited for a reply to each call
    /// on the last, which won't come. On this one `first` is said before anything kept is written again, and `then`
    /// after all of it and before anything sent from now on.
    pub fn connected(
        &mut self,
        first: impl IntoIterator<Item = Out>,
        then: impl IntoIterator<Item = Out>,
    ) -> (Connection, Vec<W>) {
        let lost = self.close();
        self.connections += 1;
        let id = Connection(self.connections);
        let said = |message| Queued::Loose(Frame::Said(message));
        let again: Vec<Queued<Out>> = self.outbox.unsettled().map(|(stamp, _, _)| Queued::Kept(stamp)).collect();
        let queue = first.into_iter().map(said).chain(again).chain(then.into_iter().map(said)).collect();
        self.open = Some(Open { id, said_hello: false, greeted: false, told: None, queue });
        (id, lost)
    }

    /// The connection has ended: who waited for a reply to each call made on it. Word of one that isn't the
    /// connection there is now changes nothing.
    pub fn disconnected(&mut self, connection: Connection) -> Vec<W> {
        if self.connection() == Some(connection) { self.close() } else { Vec::new() }
    }

    /// The other end is gone for good, with whatever it had: everyone who waited for an answer or a reply. Nothing
    /// kept for it is written to whatever takes its place.
    pub fn gone(&mut self) -> Vec<W> {
        let unanswered = self.outbox.gone().into_iter().filter_map(|(_, sent, _)| sent.waiter);
        let mut waiting: Vec<W> = unanswered.collect();
        waiting.extend(self.close());
        self.inbox = Inbox::new();
        waiting
    }

    /// What `frame`, read from `connection`, brought, if that's for whoever has this end to act on. A frame read
    /// from a connection that isn't the one there is now brings nothing.
    pub fn read<In>(&mut self, connection: Connection, frame: Frame<In>) -> Option<Arrived<Out, In, W>> {
        let open = self.open.as_mut().filter(|open| open.id == connection)?;
        match frame {
            Frame::Hello { reached } => {
                self.outbox.connected(reached);
                open.greeted = true;
                None
            }
            Frame::Reached(reached) => {
                self.outbox.taken(reached);
                None
            }
            Frame::Delivered { stamp, asks, answers, message } => self.take(stamp, asks, answers, message),
            Frame::Call { id, message } => Some(Arrived::Call { call: Called { connection, id }, message }),
            Frame::Reply { id, message } => {
                let waiter = self.calling.remove(&id)?;
                Some(Arrived::Reply { waiter, reply: message })
            }
            Frame::Said(message) => Some(Arrived::Said { message }),
        }
    }

    fn take<In>(
        &mut self,
        stamp: Stamp,
        asks: bool,
        answers: Option<Stamp>,
        message: In,
    ) -> Option<Arrived<Out, In, W>> {
        if !self.inbox.take(stamp) {
            return None;
        }
        let Some(to) = answers else {
            // Its sender keeps one that asks until it's answered, so it can't be lost, and holds nothing else up.
            if asks {
                self.inbox.handled(stamp);
            }
            return Some(Arrived::Delivered { stamp, asks, message });
        };
        self.inbox.handled(stamp);
        // Nothing waits for an answer to what was taken back, or to what an earlier life of this end asked.
        let Sent { message: asked, waiter, .. } = self.outbox.answered(to)?;
        Some(Arrived::Answer { asked, waiter: waiter?, answer: message })
    }

    fn keep(&mut self, sent: Sent<Out, W>, until: Until) -> Stamp {
        let stamp = self.outbox.send(sent, until);
        if let Some(open) = &mut self.open {
            open.queue.push_back(Queued::Kept(stamp));
        }
        stamp
    }

    fn say_frame(&mut self, on: Option<Connection>, frame: Frame<Out>) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| on.is_none_or(|on| on == open.id)) else { return false };
        open.queue.push_back(Queued::Loose(frame));
        true
    }

    /// Lets go of the connection there is, if any: who waited for a reply on it.
    fn close(&mut self) -> Vec<W> {
        if self.open.take().is_some() {
            self.outbox.disconnected();
        }
        std::mem::take(&mut self.calling).into_values().collect()
    }
}

impl<Out: Clone, W> End<Out, W> {
    /// The next frame to write on `connection`, or `None` if there's nothing to write yet, or it isn't the connection
    /// there is now. First this end's hello, and then nothing until the other end's has been read. From then on, how
    /// far this end has got whenever that has moved, and otherwise what's sent, in the order it was sent.
    pub fn write(&mut self, connection: Connection) -> Option<Frame<Out>> {
        let open = self.open.as_mut().filter(|open| open.id == connection)?;
        let reached = self.inbox.reached();
        if !open.said_hello {
            (open.said_hello, open.told) = (true, reached);
            return Some(Frame::Hello { reached });
        }
        if !open.greeted {
            return None;
        }
        if let Some(reached) = reached.filter(|reached| open.told != Some(*reached)) {
            open.told = Some(reached);
            return Some(Frame::Reached(reached));
        }
        loop {
            match open.queue.pop_front()? {
                Queued::Loose(frame) => return Some(frame),
                Queued::Kept(stamp) => {
                    if let Some(sent) = self.outbox.writing(stamp) {
                        let (asks, answers, message) = (sent.waiter.is_some(), sent.answers, sent.message.clone());
                        return Some(Frame::Delivered { stamp, asks, answers, message });
                    }
                }
            }
        }
    }
}
