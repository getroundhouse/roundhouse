//! What comes back: a save's reply, a text of the file read, and a merge made.

use std::sync::Arc;

use protocol::model::{FilePatched, FileVersion};

use super::edit::{Block, Saving};
use super::jobs::{OfRead, Way};
use super::{Landed, Merge, ReadIn, Step, Steps, Ticket, UnsavedEdit};
use crate::ClientError;

/// How many saves in a row may go unapplied before the edit stops saving and says why, rather than go round for as
/// long as the file keeps changing. One goes unapplied where an agent changed the lines around what's typed, and the
/// next is made from the file read again, so it's applied unless the file changed again meanwhile. Five in a row is the
/// file changing under every read and save for a second or more, as the worker pauses for each, which is long enough to
/// tell a file written without pause from an agent's write or two, and short enough that the bar says so soon.
pub(super) const NOT_APPLIED_AT_MOST: usize = 5;

/// Why a save stops after [`NOT_APPLIED_AT_MOST`], worded to follow "Couldn't save: ".
const KEEPS_CHANGING: &str = "the file keeps changing";

/// What a read of the file found.
#[derive(Clone, Debug)]
pub enum Read {
    /// With the version the read gave it.
    Text(Arc<str>, Option<FileVersion>),
    /// Gone, too big, an image or a video, or the hub couldn't read it, with why, worded to follow "Couldn't save: ".
    NotText(String),
    /// It couldn't be read, as when the connection went, so nothing is known of it.
    Failed,
}

impl UnsavedEdit {
    /// The reply to the save given `ticket`. One that isn't applied is saved again once the file is read again and the
    /// edit merged with it, up to [`NOT_APPLIED_AT_MOST`] in a row, and one that failed blocks the edit with why,
    /// worded for the person.
    pub fn saved(&mut self, ticket: Ticket, reply: Result<FilePatched, ClientError>) -> Steps {
        let Some(Saving { sent, read_meanwhile, .. }) = self.answered(ticket) else { return Steps::default() };
        let read_again = match reply {
            Ok(FilePatched::Applied { .. }) => {
                (self.read, self.unanswered, self.not_applied) = (sent, None, 0);
                read_meanwhile
            }
            Ok(FilePatched::AppliedOverChanges) => {
                (self.read, self.unanswered, self.not_applied) = (sent, None, 0);
                true
            }
            Ok(FilePatched::NotApplied) => {
                self.not_applied += 1;
                if self.not_applied < NOT_APPLIED_AT_MOST {
                    self.wants.save = true;
                } else {
                    self.block = Some(Block::Failed(crate::refusals::couldnt_because("save", KEEPS_CHANGING)));
                }
                true
            }
            Ok(FilePatched::Unknown) => {
                (self.unanswered, self.wants.save) = (Some(sent), true);
                true
            }
            // It may have been written before the connection went, which a text read that's exactly it says.
            Err(e) => {
                self.unanswered = Some(sent);
                self.block = Some(Block::Failed(crate::refusals::couldnt("save", &e)));
                read_meanwhile
            }
        };
        let mut steps = Steps::default();
        if read_again {
            let ticket = Ticket::next();
            self.awaiting = Some(ticket);
            steps.push(Step::Read(ticket));
        }
        self.carry_on(steps)
    }

    /// What's read of the file, as asked for with `ticket`. A text is merged with what's typed. Where the file isn't
    /// text now, the lines go only if nothing typed is lost, and otherwise stay. A save waiting for it fails with why,
    /// rather than go again from the text it was refused for. A save waiting for a read that failed goes, and says why
    /// it fails.
    pub fn read(&mut self, ticket: Ticket, read: Read) -> Steps {
        let newer_merging = self.job.as_ref().and_then(|job| job.of.as_ref()).is_some_and(|of| ticket < of.ticket);
        if ticket < self.known_from || newer_merging {
            return Steps::default();
        }
        if let Some(saving) = &mut self.saving {
            saving.read_meanwhile = true;
            return Steps::default();
        }
        let awaited = self.awaiting.take_if(|awaiting| *awaiting <= ticket).is_some();
        let mut steps = Steps::default();
        match read {
            Read::Text(text, version) => {
                // A choice being made goes on over the newer text, as the person chose.
                let way = self.job.as_ref().map_or(Way::Merge, |job| job.way);
                steps.push(Step::Merge(self.job(Some(OfRead { ticket, read: ReadIn { version } }), way, text)));
            }
            Read::NotText(why) if awaited && self.wants.save => {
                self.block = Some(Block::Failed(crate::refusals::couldnt_because("save", &why)));
            }
            Read::NotText(_) if self.loses_nothing() => steps.push(Step::LetGo),
            Read::NotText(_) | Read::Failed => {}
        }
        self.carry_on(steps)
    }

    /// Takes a merge made of what [`Step::Merge`] gave, unless a newer one is being made, or the person typed since it
    /// was, when it's made again from what they typed.
    pub fn merged(&mut self, merge: Merge) -> Landed {
        let Merge { of, merged } = merge;
        if self.job.as_ref().is_none_or(|job| job.job != of.job) {
            return Landed { put_in: false, then: Steps::default(), read: None };
        }
        if of.edited != self.edited {
            let again = self.job(of.of, of.way, of.text);
            return Landed { put_in: false, then: Steps(vec![Step::Merge(again)]), read: None };
        }
        self.job = None;
        if let Some(read) = &of.of {
            self.known_from = read.ticket.after();
        }
        // The file was read, or chosen over what was sent, so what a lost save sent tells nothing any more.
        if of.of.is_some() || of.way == Way::Take {
            self.unanswered = None;
        }
        let put_in = merged.is_some();
        if let Some(merged) = merged {
            (self.read, self.edited) = (of.text, merged);
            if matches!(self.block, Some(Block::Clash(_))) || !self.is_changed() {
                self.block = None;
            }
        } else {
            self.block = Some(Block::Clash(of.text));
        }
        let read = of.of.map(|of| of.read);
        Landed { put_in, then: self.carry_on(Steps::default()), read }
    }

    /// The save that's out, if it's the one given `ticket`, which is answered now, so every read asked for till now may
    /// be older than what the answer says.
    fn answered(&mut self, ticket: Ticket) -> Option<Saving> {
        let saving = self.saving.take_if(|saving| saving.ticket == ticket)?;
        self.known_from = Ticket::next();
        Some(saving)
    }
}
