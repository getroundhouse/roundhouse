use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::jobs::{OfRead, Way};
use super::{Blocked, ReadIn, State, Step, Steps, ToMerge, ToSave};

/// A worktree's file as the app last read it, and as the person has typed in it, saved as a patch against the text
/// read, so an agent's change to other lines meanwhile is kept, and kept the other way round when the file is read
/// again. It's the one record of both, so whatever shows the lines gives it each text typed and read, and does what it
/// says.
///
/// Its caller keeps the text's line endings as they were read. An editor that changed them would change every line,
/// and the patch would be the whole text, which conflicts with any other change.
#[derive(Debug)]
pub struct UnsavedEdit {
    /// The file's text as last read or saved, which the next save is made from.
    pub(super) read: Arc<str>,
    /// The lines' text, as last typed or put in.
    pub(super) edited: Arc<str>,
    /// A read asked for before this may be older than what's known of the file, from a save's reply or a later read.
    pub(super) known_from: Ticket,
    pub(super) saving: Option<Saving>,
    /// The text of a write that may have succeeded, for comparison with a later read.
    pub(super) unconfirmed_write: Option<Arc<str>>,
    /// A merge being made off the thread that draws. Only the newest lands.
    pub(super) job: Option<ToMerge>,
    /// A save needs a fresh base. Wait through both the read and its merge.
    pub(super) recovering: bool,
    pub(super) block: Option<Block>,
    pub(super) save_requested: bool,
    /// A follow-up patch after a read or newer typing belongs to the same connection.
    pub(super) origin: Option<crate::Round>,
    /// Saves in a row that weren't applied, since the person last did anything, as the file kept changing under them.
    pub(super) not_applied: usize,
}

/// When a save or a read of the file was asked for, among the others, so an answer to one asked for before what's
/// known of the file since is told apart, since replies to different requests can come in any order. Tickets are given
/// out in order across every edit, so one an older edit gave out is older than anything a newer edit knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ticket(u64);

static NEXT: AtomicU64 = AtomicU64::new(0);

impl Ticket {
    pub(super) fn next() -> Ticket {
        Ticket(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// The first after it, which a read of the file answered with it dates what's known from.
    pub(super) fn after(self) -> Ticket {
        Ticket(self.0 + 1)
    }
}

/// The save that's out, and not yet answered.
#[derive(Clone, Debug)]
pub(super) struct Saving {
    pub(super) ticket: Ticket,
    pub(super) sent: Arc<str>,
    /// The file may have changed while it's out, as a read answered meanwhile, or [`UnsavedEdit::read_again`], says. A
    /// read then could find it before the save's write or after, so it's read once the save is answered.
    pub(super) read_meanwhile: bool,
}

/// What stops anything being saved until the person chooses.
#[derive(Clone, Debug)]
pub(super) enum Block {
    /// The newer text of the file that the edit clashes with.
    Clash(Arc<str>),
    /// Why a save failed, worded for the person.
    Failed(String),
}

impl UnsavedEdit {
    pub fn new(read: impl Into<Arc<str>>) -> Self {
        let read = read.into();
        Self {
            edited: read.clone(),
            read,
            known_from: Ticket::next(),
            saving: None,
            unconfirmed_write: None,
            job: None,
            recovering: false,
            block: None,
            save_requested: false,
            origin: None,
            not_applied: 0,
        }
    }

    pub fn state(&self) -> State<'_> {
        match &self.block {
            Some(Block::Clash(_)) => State::Blocked(Blocked::Clash),
            Some(Block::Failed(why)) => State::Blocked(Blocked::Failed(why)),
            None if self.saving.is_some() => State::Saving,
            None if self.is_changed() => State::NotSaved,
            None => State::Saved,
        }
    }

    /// The file may have changed in the worktree, so it's read now, or once the save that's out is answered, since a
    /// read meanwhile could find the file before the save's write or after.
    pub fn read_again(&mut self) -> Steps {
        match &mut self.saving {
            Some(saving) => {
                saving.read_meanwhile = true;
                Steps::default()
            }
            None => Steps(vec![Step::Read(Ticket::next())]),
        }
    }

    /// The ticket and version of the read being merged into what's typed. A choice that replaces the merge
    /// stops this reporting the read, even before the choice lands.
    pub fn merging(&self) -> Option<(Ticket, &ReadIn)> {
        let of = self.job.as_ref()?.of.as_ref()?;
        Some((of.ticket, &of.read))
    }

    /// Whether the lines hold what the file, as far as it's known, doesn't.
    pub(super) fn is_changed(&self) -> bool {
        self.edited != self.read
    }

    /// Whether the lines can go, for another file or for what a read shows in their place, with nothing typed lost:
    /// nothing's unsaved or being saved, or what is is being dropped for the file.
    pub(super) fn loses_nothing(&self) -> bool {
        let dropping = self.job.as_ref().is_some_and(|job| job.way == Way::Take);
        self.block.is_none() && !self.save_pending() && (!self.is_changed() || dropping)
    }

    pub(super) fn job(&mut self, of: Option<OfRead>, way: Way, text: Arc<str>) -> ToMerge {
        let job = ToMerge {
            job: Ticket::next(),
            of,
            way,
            // If a read confirms the write, merge newer typing against what we sent.
            made_from: if self.unconfirmed_write.as_ref() == Some(&text) { text.clone() } else { self.read.clone() },
            edited: self.edited.clone(),
            text,
        };
        self.job = Some(job.clone());
        job
    }

    /// An interactive Quit can wait through a read or merge that may start another save.
    pub fn save_pending(&self) -> bool {
        self.saving.is_some() || self.save_requested
    }

    pub(super) fn carry_on(&mut self, mut steps: Steps) -> Steps {
        if self.block.is_some() {
            self.save_requested = false;
        }
        if self.save_requested && self.saving.is_none() && self.job.is_none() && !self.recovering {
            self.save_requested = false;
            if self.is_changed() {
                let ticket = Ticket::next();
                self.saving = Some(Saving { ticket, sent: self.edited.clone(), read_meanwhile: false });
                steps.push(Step::Save(ToSave { ticket, read: self.read.clone(), sent: self.edited.clone() }));
            }
        }
        if !self.save_pending() {
            self.origin = None;
        }
        steps
    }
}
