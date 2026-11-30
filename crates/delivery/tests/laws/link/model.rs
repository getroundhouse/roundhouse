//! The two ends, the connections between them, and each thing that can happen.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use delivery::{Arrived, Called, Connection, End, Frame, Numbering, Stamp, Withdrawn};

use crate::world::Way;

/// What crosses. A number is the order the first end sent it in, among everything it sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Message {
    /// Said first on each connection.
    Setting,
    /// Said on each connection after everything kept from before it.
    Picture,
    Told(u32),
    Asked(u32),
    Called(u32),
    Said(u32),
    Answer(u32),
    Reply(u32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
    Tell,
    Ask,
    Call,
    Say,
    /// A connection starts, in place of any there is, which neither end is told has ended.
    Connect,
    Write(Way, usize),
    Arrive(Way, usize),
    /// The second end is done with one of the messages it took, in whatever order, and answers it if it asks.
    Handle(usize),
    /// The second end replies to the oldest call it has, whichever connection that came on.
    Reply,
    Drop,
    Withdraw(usize),
    /// A frame written on the connection before this one arrives now.
    LateFrame,
    /// Each end hears now that the connection before this one ended.
    LateDrop,
    /// The first end starts again with nothing, in a new numbering.
    FirstStartsAgain,
    /// The second end starts again with nothing but its record of what it handled.
    SecondStartsAgain,
    /// The second end is gone for good, which the first is told, and another takes its place.
    SecondReplaced,
}

type Ends = (Connection, Connection);

pub(crate) struct Link {
    pub(super) first: End<Message, u32>,
    pub(super) second: End<Message, u32>,
    pub(super) numberings: u64,
    pub(super) on: Option<Ends>,
    pub(super) there: VecDeque<Frame<Message>>,
    pub(super) back: VecDeque<Frame<Message>>,
    /// The connection before this one, and a frame written on it that never arrived.
    pub(super) before: Option<(Ends, Option<Frame<Message>>)>,
    pub(super) next: u32,
    /// The first of what the first end sent since the connection there is now started.
    pub(super) since_connecting: u32,
    /// What the connection there is now has brought the second end, in order.
    pub(super) brought: Vec<Message>,
    pub(super) stamps: BTreeMap<u32, Stamp>,
    /// What the second end took and isn't done with, and the calls it hasn't replied to, in its memory.
    pub(super) under_way: Vec<(Stamp, Message)>,
    pub(super) calls: VecDeque<(Called, u32)>,
    /// What the second end's record says it handled, which outlasts it.
    pub(super) recorded: BTreeSet<u32>,
    pub(super) handled: Vec<u32>,
    pub(super) answered: Vec<u32>,
    pub(super) heard: Vec<u32>,
    pub(super) called: BTreeSet<u32>,
    pub(super) replied: Vec<u32>,
    pub(super) lost: Vec<u32>,
    /// Told or asked, and not given up on: each has to be handled, and answered if it asked.
    pub(super) owed: BTreeSet<u32>,
    pub(super) asked: BTreeSet<u32>,
    /// Taken back before it was ever written: none may be handled.
    pub(super) never: BTreeSet<u32>,
    /// Taken back, or lost with an end: none may be answered.
    pub(super) given_up: BTreeSet<u32>,
    pub(super) broken: Vec<String>,
}

impl Link {
    pub(crate) fn new() -> Self {
        Self {
            first: End::new(Numbering::new(1)),
            second: End::new(Numbering::new(2)),
            numberings: 2,
            on: None,
            there: VecDeque::new(),
            back: VecDeque::new(),
            before: None,
            next: 1,
            since_connecting: 1,
            brought: Vec::new(),
            stamps: BTreeMap::new(),
            under_way: Vec::new(),
            calls: VecDeque::new(),
            recorded: BTreeSet::new(),
            handled: Vec::new(),
            answered: Vec::new(),
            heard: Vec::new(),
            called: BTreeSet::new(),
            replied: Vec::new(),
            lost: Vec::new(),
            owed: BTreeSet::new(),
            asked: BTreeSet::new(),
            never: BTreeSet::new(),
            given_up: BTreeSet::new(),
            broken: Vec::new(),
        }
    }

    pub(crate) fn take_step(&mut self, step: Step) {
        match step {
            Step::Tell | Step::Ask | Step::Call | Step::Say => self.send(step),
            Step::Connect => self.connect(),
            Step::Write(way, count) => self.write(way, count),
            Step::Arrive(way, count) => self.arrive(way, count),
            Step::Handle(pick) => self.handle(pick),
            Step::Reply => self.reply(),
            Step::Drop => self.drop_connection(),
            Step::Withdraw(pick) => self.withdraw(pick),
            Step::LateFrame => self.late_frame(),
            Step::LateDrop => self.late_drop(),
            Step::FirstStartsAgain => {
                self.give_up_on_what_isnt_finished();
                // Whatever waited for a reply is gone with it.
                let waiting = |id: &&u32| !self.replied.contains(id) && !self.lost.contains(id);
                let waited: Vec<u32> = self.called.iter().filter(waiting).copied().collect();
                self.lost.extend(waited);
                self.first = End::new(self.next_numbering());
                self.forget_the_connection();
            }
            Step::SecondStartsAgain => {
                self.second = End::new(self.next_numbering());
                (self.under_way, self.calls) = (Vec::new(), VecDeque::new());
                self.drop_connection();
            }
            Step::SecondReplaced => {
                let waited = self.first.gone();
                self.lost.extend(waited.into_iter().filter(|id| self.called.contains(id)));
                self.give_up_on_what_isnt_finished();
                self.second = End::new(self.next_numbering());
                (self.under_way, self.calls, self.recorded) = (Vec::new(), VecDeque::new(), BTreeSet::new());
                self.forget_the_connection();
            }
        }
    }

    /// Connects, and lets everything through, which leaves nothing to do. Each round lets each end hear what the
    /// other wrote in the one before: the hellos, then what was sent, then its answers, then that they arrived.
    pub(crate) fn settle(&mut self) {
        self.connect();
        for way in [Way::There, Way::Back].into_iter().cycle().take(8) {
            self.write(way, usize::MAX);
            self.arrive(way, usize::MAX);
            while !self.under_way.is_empty() {
                self.handle(0);
            }
            while !self.calls.is_empty() {
                self.reply();
            }
        }
    }

    fn send(&mut self, step: Step) {
        let id = self.next;
        self.next += 1;
        match step {
            Step::Tell => {
                self.stamps.insert(id, self.first.tell(Message::Told(id)));
                self.owed.insert(id);
            }
            Step::Ask => {
                self.stamps.insert(id, self.first.ask(Message::Asked(id), id));
                self.owed.insert(id);
                self.asked.insert(id);
            }
            Step::Call => match self.first.call(Message::Called(id), id) {
                Ok(_) => drop(self.called.insert(id)),
                Err(nobody_to_reply) => self.lost.push(nobody_to_reply),
            },
            _ => drop(self.first.say(Message::Said(id))),
        }
    }

    fn connect(&mut self) {
        self.before = self.on.map(|ends| (ends, self.there.pop_front()));
        let (first, lost) = self.first.connected([Message::Setting], [Message::Picture]);
        let (second, _) = self.second.connected([], []);
        self.lost.extend(lost);
        self.on = Some((first, second));
        self.start_of_a_connection();
    }

    fn start_of_a_connection(&mut self) {
        (self.there, self.back, self.brought) = (VecDeque::new(), VecDeque::new(), Vec::new());
        self.since_connecting = self.next;
    }

    fn write(&mut self, way: Way, count: usize) {
        let Some((first, second)) = self.on else { return };
        for _ in 0..count {
            let (frame, wire) = match way {
                Way::There => (self.first.write(first), &mut self.there),
                Way::Back => (self.second.write(second), &mut self.back),
            };
            let Some(frame) = frame else { return };
            wire.push_back(frame);
        }
    }

    fn arrive(&mut self, way: Way, count: usize) {
        let Some((first, second)) = self.on else { return };
        for _ in 0..count {
            match way {
                Way::There => {
                    let Some(frame) = self.there.pop_front() else { return };
                    if let Some(brought) = self.second.read(second, frame) {
                        self.second_is_brought(brought);
                    }
                }
                Way::Back => {
                    let Some(frame) = self.back.pop_front() else { return };
                    match self.first.read(first, frame) {
                        Some(Arrived::Answer { asked: Message::Asked(id), waiter, answer: Message::Answer(to) })
                            if id == waiter && id == to =>
                        {
                            self.answered.push(id);
                        }
                        Some(Arrived::Reply { waiter, reply: Message::Reply(to) }) if waiter == to => {
                            self.replied.push(waiter);
                        }
                        None => {}
                        Some(other) => self.broken.push(format!("the first end was brought {other:?}")),
                    }
                }
            }
        }
    }

    fn second_is_brought(&mut self, brought: Arrived<Message, Message, u32>) {
        let message = match brought {
            Arrived::Delivered { stamp, message, .. } => {
                self.under_way.push((stamp, message));
                message
            }
            Arrived::Call { call, message: Message::Called(id) } => {
                self.calls.push_back((call, id));
                Message::Called(id)
            }
            Arrived::Said { message } => message,
            other => return self.broken.push(format!("the second end was brought {other:?}")),
        };
        if let Some(why) = self.out_of_order(message) {
            self.broken.push(format!("{message:?} arrived {why}, after {:?}", self.brought));
        }
        if let Message::Said(id) = message {
            self.heard.push(id);
        }
        self.brought.push(message);
    }

    fn handle(&mut self, pick: usize) {
        if self.under_way.is_empty() {
            return;
        }
        let (stamp, message) = self.under_way.remove(pick % self.under_way.len());
        let (Message::Told(id) | Message::Asked(id)) = message else {
            return self.broken.push(format!("{message:?} was delivered"));
        };
        // Its record says what it handled before it started again, so it handles that no more.
        if self.recorded.insert(id) {
            self.handled.push(id);
        }
        if matches!(message, Message::Asked(_)) {
            self.second.answer(stamp, Message::Answer(id));
        } else {
            self.second.done(stamp);
        }
    }

    fn reply(&mut self) {
        if let Some((call, id)) = self.calls.pop_front() {
            self.second.reply(call, Message::Reply(id));
        }
    }

    fn drop_connection(&mut self) {
        if let Some((first, second)) = self.on.take() {
            self.lost.extend(self.first.disconnected(first));
            self.second.disconnected(second);
        }
        self.start_of_a_connection();
    }

    /// An end started with nothing, so nothing of the connection it had is there for it to be told of.
    fn forget_the_connection(&mut self) {
        (self.on, self.before) = (None, None);
        self.start_of_a_connection();
    }

    fn withdraw(&mut self, pick: usize) {
        let unfinished: Vec<u32> = self.owed.iter().copied().filter(|id| !self.is_finished(*id)).collect();
        if unfinished.is_empty() {
            return;
        }
        let id = unfinished[pick % unfinished.len()];
        match self.first.withdraw(self.stamps[&id]) {
            Withdrawn::Unsent(_) => drop((self.give_up_on(id), self.never.insert(id))),
            Withdrawn::MaybeTaken(_) => self.give_up_on(id),
            // The other end had it, and this end has heard so.
            Withdrawn::NotKept => {}
        }
    }

    fn late_frame(&mut self) {
        let Some(((_, second), late)) = &mut self.before else { return };
        if let Some(brought) = late.take().and_then(|late| self.second.read(*second, late)) {
            self.broken.push(format!("a frame from the connection before brought {brought:?}"));
        }
    }

    fn late_drop(&mut self) {
        let Some(((first, second), _)) = self.before else { return };
        let lost = self.first.disconnected(first);
        self.second.disconnected(second);
        if !lost.is_empty() || self.first.connection() != self.on.map(|(first, _)| first) {
            self.broken.push(format!("the connection before ending lost {lost:?} of the one there is"));
        }
    }

    fn is_finished(&self, id: u32) -> bool {
        if self.asked.contains(&id) { self.answered.contains(&id) } else { self.handled.contains(&id) }
    }

    fn give_up_on_what_isnt_finished(&mut self) {
        let unfinished: Vec<u32> = self.owed.iter().copied().filter(|id| !self.is_finished(*id)).collect();
        for id in unfinished {
            self.give_up_on(id);
        }
    }

    fn give_up_on(&mut self, id: u32) {
        self.owed.remove(&id);
        self.given_up.insert(id);
    }

    fn next_numbering(&mut self) -> Numbering {
        self.numberings += 1;
        Numbering::new(self.numberings)
    }
}
