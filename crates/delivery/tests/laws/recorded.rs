//! An outbox with the record its end keeps of it.

use std::collections::BTreeMap;

use delivery::{Number, Numbering, Outbox, Stamp, Until, Withdrawn};

/// An outbox, and the record its end keeps of it as it would keep a table: a row goes in before its message can be
/// written, and comes out once the message is finished with. A process that starts again has only the rows.
pub(crate) struct Recorded<M> {
    pub(crate) outbox: Outbox<M>,
    /// The last number given to a message the record took.
    numbered: Number,
    rows: BTreeMap<Number, (M, Until)>,
}

impl<M: Copy + PartialEq> Recorded<M> {
    pub(crate) fn new(numbering: Numbering) -> Self {
        Self { outbox: Outbox::new(numbering), numbered: Number::BEFORE_FIRST, rows: BTreeMap::new() }
    }

    /// Sends `message`, unless its record is to refuse it.
    pub(crate) fn send(&mut self, message: M, until: Until, refused: bool) -> Option<Stamp> {
        let (numbered, rows) = (&mut self.numbered, &mut self.rows);
        let record = |stamp: Stamp, message: &M| {
            if refused {
                return Err(());
            }
            *numbered = stamp.number;
            rows.insert(stamp.number, (*message, until));
            Ok(())
        };
        self.outbox.send_recorded(message, until, record).ok()
    }

    pub(crate) fn connected(&mut self, reached: Option<Stamp>) {
        self.outbox.connected(reached);
        if let Some(reached) = reached {
            self.finished_through(reached);
        }
    }

    pub(crate) fn taken(&mut self, reached: Stamp) {
        self.outbox.taken(reached);
        self.finished_through(reached);
    }

    /// What was only told, and the other end has, leaves the record.
    fn finished_through(&mut self, reached: Stamp) {
        if reached.numbering == self.outbox.numbering() {
            self.rows.retain(|number, (_, until)| *number > reached.number || *until == Until::Answered);
        }
    }

    pub(crate) fn answered(&mut self, stamp: Stamp) -> Option<M> {
        let message = self.outbox.answered(stamp)?;
        self.rows.remove(&stamp.number);
        Some(message)
    }

    pub(crate) fn withdraw(&mut self, stamp: Stamp) -> Withdrawn<M> {
        let withdrawn = self.outbox.withdraw(stamp);
        if withdrawn != Withdrawn::NotKept {
            self.rows.remove(&stamp.number);
        }
        withdrawn
    }

    pub(crate) fn gone(&mut self) -> Vec<M> {
        self.rows.clear();
        self.outbox.gone().into_iter().map(|(_, message, _)| message).collect()
    }

    /// Its process starts again, with its record and nothing else.
    pub(crate) fn start_again(&mut self) {
        let rows = self.rows.iter().map(|(number, (message, until))| (*number, *message, *until));
        self.outbox = Outbox::resumed(self.outbox.numbering(), self.numbered, rows);
    }

    /// Whether the record holds anything but what the outbox isn't finished with.
    pub(crate) fn record_is_off(&self) -> bool {
        let unsettled = self.outbox.unsettled().map(|(stamp, message, until)| (stamp.number, (*message, until)));
        unsettled.collect::<BTreeMap<_, _>>() != self.rows
    }
}
