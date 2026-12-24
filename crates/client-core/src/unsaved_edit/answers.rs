//! What comes back: a save's reply, a text of the file read, and a merge made.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{FilePatched, FileVersion};

use super::edit::Block;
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
#[derive(Debug)]
pub enum Read {
    /// With the version the read gave it.
    Text(Arc<str>, Option<FileVersion>),
    /// Gone, too big, an image or a video, or the hub couldn't read it, with why, worded to follow "Couldn't save: ".
    NotText(String),
    /// It couldn't be read, as when the connection went, so nothing is known of it.
    Failed(ClientError),
}

impl UnsavedEdit {
    /// Handles the reply for `ticket`. An unapplied patch triggers a fresh read and merge before retrying.
    /// Repeated refusals or a failed save block the edit with a reason to show the user.
    pub fn saved(&mut self, ticket: Ticket, reply: Result<FilePatched, ClientError>) -> Steps {
        let Some(save) = self.saving.take_if(|s| s.ticket == ticket) else { return Steps::default() };
        // Only a read requested after this outcome can establish the next base.
        self.known_from = Ticket::next();
        self.recovering = match reply {
            Ok(applied @ (FilePatched::Applied { .. } | FilePatched::AppliedOverChanges)) => {
                (self.read, self.unconfirmed_write, self.not_applied) = (save.sent, None, 0);
                save.read_meanwhile || applied == FilePatched::AppliedOverChanges
            }
            Ok(FilePatched::NotApplied) => {
                self.not_applied += 1;
                if self.not_applied < NOT_APPLIED_AT_MOST {
                    self.save_requested = true;
                } else {
                    self.block = Some(Block::Failed(crate::refusals::couldnt_because("save", KEEPS_CHANGING)));
                }
                true
            }
            Ok(FilePatched::Unknown) => {
                self.unconfirmed_write = Some(save.sent);
                self.block = Some(Block::Failed("The hub couldn't confirm whether the file was saved.".into()));
                true
            }
            Err(e) => {
                self.block = Some(Block::Failed(crate::refusals::couldnt("save", &e)));
                // The hub can also report a worker timeout as a legacy Worker error.
                let refresh = matches!(
                    e,
                    ClientError::Rpc(rrpc::Error::Timeout)
                        | ClientError::Io(_)
                        | ClientError::Unexpected(_)
                        | ClientError::Api(ApiError { code: ErrorCode::Worker, .. })
                );
                if refresh || matches!(e, ClientError::Rpc(rrpc::Error::Disconnected)) {
                    self.unconfirmed_write = Some(save.sent);
                }
                save.read_meanwhile || refresh
            }
        };
        let steps = if self.recovering { self.read_again() } else { Steps::default() };
        self.carry_on(steps)
    }

    /// What's read of the file, as asked for with `ticket`. A text is merged with what's typed. Where the file isn't
    /// text now, the lines go only if nothing typed is lost, and otherwise stay. A save waiting for it fails with why,
    /// so a disconnect during recovery can't resend the refused patch on a new connection.
    pub fn read(&mut self, ticket: Ticket, read: Read) -> Steps {
        let newer_merging = self.job.as_ref().and_then(|job| job.of.as_ref()).is_some_and(|of| ticket < of.ticket);
        if ticket < self.known_from || newer_merging {
            return Steps::default();
        }
        if let Some(saving) = &mut self.saving {
            saving.read_meanwhile = true;
            return Steps::default();
        }
        let waiting = self.recovering && self.save_requested;
        self.recovering &= matches!(read, Read::Text(..));
        let mut steps = Steps::default();
        match read {
            Read::Text(text, version) => {
                // A choice being made goes on over the newer text, as the person chose.
                let way = self.job.as_ref().map_or(Way::Merge, |job| job.way);
                steps.push(Step::Merge(self.job(Some(OfRead { ticket, read: ReadIn { version } }), way, text)));
            }
            Read::NotText(why) if waiting => {
                self.block = Some(Block::Failed(crate::refusals::couldnt_because("save", &why)));
            }
            Read::Failed(error) if waiting => {
                self.block = Some(Block::Failed(crate::refusals::couldnt("save", &error)));
            }
            Read::NotText(_) if self.loses_nothing() => steps.push(Step::LetGo),
            Read::NotText(_) | Read::Failed(_) => {}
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
        self.recovering = false;
        if let Some(read) = &of.of {
            self.known_from = read.ticket.after();
        }
        // A read after a timeout can still precede the write. Keep the sent text until
        // the file changes so a later read can recognize it under newer typing.
        if of.text != self.read || of.way == Way::Take {
            self.unconfirmed_write = None;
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
}
