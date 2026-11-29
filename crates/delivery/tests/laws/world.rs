//! Two ends and the connection between them, as a test drives them, and what has to be true of them once everything
//! has got through.

use std::collections::{BTreeSet, VecDeque};

use delivery::{Numbering, Stamp, Withdrawn};

use crate::ends::{Message, Receiver, Sender, line_of};

/// Which way something crosses: messages go there, and their answers come back.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Way {
    There,
    Back,
}

/// One thing that happens. A count is how many messages, at most, and a pick is which, of however many there are.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Step {
    /// The sender sends a message that's only told.
    Tell,
    /// The sender sends a message that asks for an answer.
    Ask,
    /// The sender's record refuses a message, so it was never sent.
    Refused,
    Connect,
    /// An end writes on the connection: the sender its messages, or the receiver its answers.
    Write(Way, usize),
    /// What was written reaches the other end, which takes what it hasn't had.
    Arrive(Way, usize),
    /// One of the receiver's lines of work is done with its oldest message, records that, and answers it if it asks.
    Handle(usize),
    /// An end hears how far the other has got with what it sent that way.
    Ack(Way),
    /// The connection drops, with whatever was written and hadn't arrived.
    Drop,
    /// The sender takes back a message it isn't finished with.
    Withdraw(usize),
    /// The sender's process starts again, from its record.
    SenderStartsAgain,
    /// The sender's process starts again with no record, in a new numbering.
    SenderStartsOver,
    /// The receiver's process starts again, from its record.
    ReceiverStartsAgain,
    /// The receiver is gone for good, which the sender is told, and another takes its place with nothing.
    ReceiverReplaced,
}

pub(crate) struct World {
    sender: Sender,
    receiver: Receiver,
    lines: usize,
    connected: bool,
    /// Messages written on the connection and not yet arrived, in order. A connection delivers the first of these,
    /// or none.
    there: VecDeque<(Stamp, Message)>,
    /// Answers on their way back, each with the stamp of the message it answers.
    back: VecDeque<(Stamp, Stamp)>,
    /// The next message, which is also the order they're sent in.
    next: u32,
    numberings: u64,
    /// Each message a receiver recorded as handled, in the order it did.
    handled: Vec<u32>,
    /// Each message whose answer finished it at the sender, in the order they came.
    answered: Vec<u32>,
    /// Sent, and not given up on: each has to be handled.
    owed: BTreeSet<u32>,
    /// Those of them that ask: each has to be answered.
    owed_an_answer: BTreeSet<u32>,
    /// Never sent, or taken back before it was ever written: none may be handled.
    never: BTreeSet<u32>,
    /// Taken back, or lost with an end that started with nothing: none may be answered.
    given_up: BTreeSet<u32>,
}

impl World {
    /// With a receiver that has `lines` lines of work.
    pub(crate) fn new(lines: usize) -> Self {
        Self {
            sender: Sender::new(Numbering::new(1)),
            receiver: Receiver::new(lines, Numbering::new(2)),
            lines,
            connected: false,
            there: VecDeque::new(),
            back: VecDeque::new(),
            next: 1,
            numberings: 2,
            handled: Vec::new(),
            answered: Vec::new(),
            owed: BTreeSet::new(),
            owed_an_answer: BTreeSet::new(),
            never: BTreeSet::new(),
            given_up: BTreeSet::new(),
        }
    }

    pub(crate) fn take_step(&mut self, step: Step) {
        match step {
            Step::Tell => self.send(false, false),
            Step::Ask => self.send(true, false),
            Step::Refused => self.send(true, true),
            Step::Connect => self.connect(),
            Step::Write(way, count) => self.write(way, count),
            Step::Arrive(way, count) => self.arrive(way, count),
            Step::Handle(pick) => self.handle(pick),
            Step::Ack(way) => self.ack(way),
            Step::Drop => self.drop_connection(),
            Step::Withdraw(pick) => self.withdraw(pick),
            Step::SenderStartsAgain => {
                self.sender.start_again();
                self.drop_connection();
            }
            Step::SenderStartsOver => self.sender_starts_over(),
            Step::ReceiverStartsAgain => {
                self.receiver.start_again();
                self.drop_connection();
            }
            Step::ReceiverReplaced => self.receiver_is_replaced(),
        }
    }

    /// Connects, and lets everything through once, which leaves nothing to do: each message has been written, taken,
    /// handled and answered, and each end has heard so.
    pub(crate) fn settle(&mut self) {
        self.connect();
        self.write(Way::There, usize::MAX);
        self.arrive(Way::There, usize::MAX);
        while self.receiver.busy() {
            self.handle(0);
        }
        self.ack(Way::There);
        self.write(Way::Back, usize::MAX);
        self.arrive(Way::Back, usize::MAX);
        self.ack(Way::Back);
    }

    fn send(&mut self, asks: bool, refused: bool) {
        let message = Message { id: self.next, asks };
        self.next += 1;
        if self.sender.sent.send(message, message.until(), refused).is_none() {
            self.never.insert(message.id);
            return;
        }
        self.owed.insert(message.id);
        if asks {
            self.owed_an_answer.insert(message.id);
        }
    }

    fn connect(&mut self) {
        if !self.connected {
            self.sender.sent.connected(self.receiver.reached());
            self.receiver.answers.connected(self.sender.reached());
            self.connected = true;
        }
    }

    fn write(&mut self, way: Way, count: usize) {
        for _ in 0..count {
            match way {
                Way::There => {
                    let Some((stamp, message)) = self.sender.sent.outbox.next_to_write() else { return };
                    self.there.push_back((stamp, *message));
                }
                Way::Back => {
                    let Some((stamp, to)) = self.receiver.answers.outbox.next_to_write() else { return };
                    self.back.push_back((stamp, *to));
                }
            }
        }
    }

    fn arrive(&mut self, way: Way, count: usize) {
        for _ in 0..count {
            match way {
                Way::There => {
                    let Some((stamp, message)) = self.there.pop_front() else { return };
                    self.receiver.arrives(stamp, message);
                }
                Way::Back => {
                    let Some((stamp, to)) = self.back.pop_front() else { return };
                    let finished = self.sender.answer_arrives(stamp, to);
                    self.answered.extend(finished.map(|message| message.id));
                }
            }
        }
    }

    fn handle(&mut self, pick: usize) {
        let handled = self.receiver.handle(pick);
        self.handled.extend(handled.map(|message| message.id));
    }

    fn ack(&mut self, way: Way) {
        if !self.connected {
            return;
        }
        match way {
            Way::There => {
                if let Some(reached) = self.receiver.reached() {
                    self.sender.sent.taken(reached);
                }
            }
            Way::Back => {
                if let Some(reached) = self.sender.reached() {
                    self.receiver.answers.taken(reached);
                }
            }
        }
    }

    fn drop_connection(&mut self) {
        self.connected = false;
        self.there.clear();
        self.back.clear();
        self.sender.sent.outbox.disconnected();
        self.receiver.answers.outbox.disconnected();
    }

    fn withdraw(&mut self, pick: usize) {
        let unsettled: Vec<Stamp> = self.sender.sent.outbox.unsettled().map(|(stamp, _, _)| stamp).collect();
        if unsettled.is_empty() {
            return;
        }
        match self.sender.sent.withdraw(unsettled[pick % unsettled.len()]) {
            Withdrawn::Unsent(message) => {
                self.give_up_on(message);
                self.never.insert(message.id);
            }
            Withdrawn::MaybeTaken(message) => self.give_up_on(message),
            // The receiver has it, so it's handled and answered all the same.
            Withdrawn::NotKept => {}
        }
    }

    /// What it wasn't finished with is gone with it. Each may have arrived, and still mustn't be handled twice.
    fn sender_starts_over(&mut self) {
        let lost: Vec<Message> = self.sender.sent.outbox.unsettled().map(|(_, message, _)| *message).collect();
        for message in lost {
            self.give_up_on(message);
        }
        self.sender = Sender::new(self.next_numbering());
        self.drop_connection();
    }

    fn receiver_is_replaced(&mut self) {
        for message in self.sender.sent.gone() {
            self.give_up_on(message);
        }
        self.receiver = Receiver::new(self.lines, self.next_numbering());
        self.drop_connection();
    }

    fn give_up_on(&mut self, message: Message) {
        self.owed.remove(&message.id);
        self.owed_an_answer.remove(&message.id);
        self.given_up.insert(message.id);
    }

    fn next_numbering(&mut self) -> Numbering {
        self.numberings += 1;
        Numbering::new(self.numberings)
    }

    /// Whether either end's record holds anything but what its outbox isn't finished with.
    pub(crate) fn a_record_is_off(&self) -> bool {
        self.sender.sent.record_is_off() || self.receiver.answers.record_is_off()
    }

    /// Each law that doesn't hold, with the messages that break it. None, if each message got across once.
    pub(crate) fn broken(&self) -> Vec<String> {
        let handled = |id: &u32| self.handled.contains(id);
        let answered = |id: &u32| self.answered.contains(id);
        let in_line = |line: usize| self.handled.iter().copied().filter(move |id| line_of(*id, self.lines) == line);
        let unfinished = self.sender.sent.outbox.unsettled().map(|(_, message, _)| message.id);
        let unanswered = self.receiver.answers.outbox.unsettled().map(|(stamp, _, _)| stamp.number.get());
        let laws: [(&str, Vec<u32>); 10] = [
            ("handled twice", twice(&self.handled)),
            ("sent, and never handled", self.owed.iter().copied().filter(|id| !handled(id)).collect()),
            ("handled, though never sent", self.never.iter().copied().filter(handled).collect()),
            (
                "handled after one its line was sent later",
                (0..self.lines).flat_map(|line| unsorted(in_line(line))).collect(),
            ),
            ("answered twice", twice(&self.answered)),
            ("asked, and never answered", self.owed_an_answer.iter().copied().filter(|id| !answered(id)).collect()),
            ("answered, though given up on", self.given_up.iter().copied().filter(answered).collect()),
            ("answered, though never handled", self.answered.iter().copied().filter(|id| !handled(id)).collect()),
            ("still kept by the sender", unfinished.collect()),
            (
                "an answer still kept by the receiver, by its number",
                unanswered.map(|n| u32::try_from(n).unwrap()).collect(),
            ),
        ];
        let broken = laws.into_iter().filter(|(_, breaking)| !breaking.is_empty());
        broken.map(|(law, breaking)| format!("{law}: {breaking:?}")).collect()
    }
}

/// Each that comes again.
fn twice(ids: &[u32]) -> Vec<u32> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| !seen.insert(*id)).collect()
}

/// Each that comes after one sent later.
fn unsorted(ids: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut latest = 0;
    let after_a_later_one = |id: &u32| {
        let later = latest;
        latest = later.max(*id);
        *id < later
    };
    ids.filter(after_a_later_one).collect()
}
