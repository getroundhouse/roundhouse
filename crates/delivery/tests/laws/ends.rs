//! The two ends: one that sends messages and takes their answers, and one that takes them, in a line of work for each
//! kind, and answers.

use std::collections::VecDeque;

use delivery::{Inbox, Numbering, Stamp, Until};

use crate::recorded::Recorded;

/// A message the sender sends, by the order it was sent in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Message {
    pub(crate) id: u32,
    pub(crate) asks: bool,
}

impl Message {
    pub(crate) fn until(self) -> Until {
        if self.asks { Until::Answered } else { Until::Taken }
    }
}

/// The end that sends, which records what it sends, and how far it got with the answers, in one write with what each
/// answer finished.
pub(crate) struct Sender {
    pub(crate) sent: Recorded<Message>,
    answers: Inbox,
    /// How far its record says it reached with the answers.
    reached: Option<Stamp>,
}

impl Sender {
    pub(crate) fn new(numbering: Numbering) -> Self {
        Self { sent: Recorded::new(numbering), answers: Inbox::new(), reached: None }
    }

    pub(crate) fn reached(&self) -> Option<Stamp> {
        self.answers.reached()
    }

    /// An answer `to` one of its messages arrives: the message it finishes, unless it came before, or nothing here
    /// waits for it.
    pub(crate) fn answer_arrives(&mut self, stamp: Stamp, to: Stamp) -> Option<Message> {
        if !self.answers.take(stamp) {
            return None;
        }
        let finished = self.sent.answered(to);
        self.answers.handled(stamp);
        self.reached = self.answers.reached();
        finished
    }

    pub(crate) fn start_again(&mut self) {
        self.sent.start_again();
        self.answers = Inbox::resumed(self.reached);
    }
}

/// The end that takes. What it has taken off the connection is in its memory only. Each line of work records how far
/// it got, in one write with what handling a message recorded and the answer it owes, and the lines are done with
/// theirs in whatever order.
pub(crate) struct Receiver {
    connection: Inbox,
    lines: Vec<Line>,
    pub(crate) answers: Recorded<Stamp>,
}

#[derive(Default)]
struct Line {
    inbox: Inbox,
    /// Taken and not done with, which only its memory holds.
    under_way: VecDeque<(Stamp, Message)>,
    /// How far its record says it reached.
    reached: Option<Stamp>,
}

impl Receiver {
    pub(crate) fn new(lines: usize, answers: Numbering) -> Self {
        let lines = std::iter::repeat_with(Line::default).take(lines).collect();
        Self { connection: Inbox::new(), lines, answers: Recorded::new(answers) }
    }

    pub(crate) fn reached(&self) -> Option<Stamp> {
        self.connection.reached()
    }

    pub(crate) fn arrives(&mut self, stamp: Stamp, message: Message) {
        if !self.connection.take(stamp) {
            return;
        }
        let line = line_of(message.id, self.lines.len());
        if self.lines[line].inbox.take(stamp) {
            self.lines[line].under_way.push_back((stamp, message));
        } else {
            // Its line recorded it before this process started.
            self.connection.handled(stamp);
        }
    }

    /// One of the lines with something under way is done with its oldest: the message, now handled.
    pub(crate) fn handle(&mut self, pick: usize) -> Option<Message> {
        let busy: Vec<usize> = (0..self.lines.len()).filter(|line| !self.lines[*line].under_way.is_empty()).collect();
        let line = &mut self.lines[*busy.get(pick % busy.len().max(1))?];
        let (stamp, message) = line.under_way.pop_front()?;
        line.inbox.handled(stamp);
        line.reached = line.inbox.reached();
        if message.asks {
            self.answers.send(stamp, Until::Taken, false);
        }
        self.connection.handled(stamp);
        Some(message)
    }

    pub(crate) fn busy(&self) -> bool {
        self.lines.iter().any(|line| !line.under_way.is_empty())
    }

    pub(crate) fn start_again(&mut self) {
        self.connection = Inbox::new();
        for line in &mut self.lines {
            line.inbox = Inbox::resumed(line.reached);
            line.under_way.clear();
        }
        self.answers.start_again();
    }
}

/// Which line of work a message is for, of `lines`.
pub(crate) fn line_of(id: u32, lines: usize) -> usize {
    id as usize % lines
}
