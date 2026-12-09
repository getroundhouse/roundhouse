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
    /// A text sent whose reply didn't say whether it was written, which the file holds if a text read is exactly it.
    pub(super) unanswered: Option<Arc<str>>,
    /// A merge being made off the thread that draws. Only the newest lands.
    pub(super) job: Option<ToMerge>,
    /// A read the edit asked for, as a save's reply said the file holds what it doesn't know, which the next save
    /// waits for, since it would be made from the text before.
    pub(super) awaiting: Option<Ticket>,
    pub(super) block: Option<Block>,
    pub(super) wants: Wants,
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

/// What's asked for and waits for what's out.
#[derive(Debug, Default)]
pub(super) struct Wants {
    pub(super) save: bool,
    /// Quitting waits to be told, with [`Step::Finished`], once no save is out or wanted.
    pub(super) finished: bool,
}

impl UnsavedEdit {
    pub fn new(read: impl Into<Arc<str>>) -> Self {
        let read = read.into();
        Self {
            edited: read.clone(),
            read,
            known_from: Ticket::next(),
            saving: None,
            unanswered: None,
            job: None,
            awaiting: None,
            block: None,
            wants: Wants::default(),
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

    /// The read asked for with `ticket`, while what's typed is taking in its text, so what the edit knows of the file
    /// once that merge lands. `None` where it's taking in no such read.
    pub fn merging(&self, ticket: Ticket) -> Option<&ReadIn> {
        let of = self.job.as_ref()?.of.as_ref().filter(|of| of.ticket == ticket)?;
        Some(&of.read)
    }

    /// Whether the lines hold what the file, as far as it's known, doesn't.
    pub(super) fn is_changed(&self) -> bool {
        self.edited != self.read
    }

    /// Whether the lines can go, for another file or for what a read shows in their place, with nothing typed lost:
    /// nothing's unsaved or being saved, or what is is being dropped for the file.
    pub(super) fn loses_nothing(&self) -> bool {
        let dropping = self.job.as_ref().is_some_and(|job| job.way == Way::Take);
        self.block.is_none() && self.saving.is_none() && !self.wants.save && (!self.is_changed() || dropping)
    }

    pub(super) fn job(&mut self, of: Option<OfRead>, way: Way, text: Arc<str>) -> ToMerge {
        let job = ToMerge {
            job: Ticket::next(),
            of,
            way,
            made_from: self.made_from(&text).clone(),
            edited: self.edited.clone(),
            text,
        };
        self.job = Some(job.clone());
        job
    }

    /// The text the edit is made from, as the newer `text` tells it: the one sent by a save whose reply never came, if
    /// the file is exactly it, and otherwise the one read.
    fn made_from<'a>(&'a self, text: &'a Arc<str>) -> &'a Arc<str> {
        if self.unanswered.as_ref() == Some(text) { text } else { &self.read }
    }

    /// Does what's wanted that nothing holds up any more: a save once no save, merge or read it waits for is out, and
    /// leaving and finishing once nothing's left to save. What blocks the edit drops what's wanted.
    pub(super) fn carry_on(&mut self, mut steps: Steps) -> Steps {
        if self.block.is_some() {
            self.wants.save = false;
        }
        if self.wants.save && self.saving.is_none() && self.job.is_none() && self.awaiting.is_none() {
            self.wants.save = false;
            if let Some(save) = self.save_to_make() {
                steps.push(Step::Save(save));
            }
        }
        let settled = self.saving.is_none() && !self.wants.save;
        if settled && std::mem::take(&mut self.wants.finished) {
            steps.push(Step::Finished);
        }
        steps
    }

    fn save_to_make(&mut self) -> Option<ToSave> {
        if !self.is_changed() {
            return None;
        }
        let ticket = Ticket::next();
        self.saving = Some(Saving { ticket, sent: self.edited.clone(), read_meanwhile: false });
        Some(ToSave { ticket, read: self.read.clone(), sent: self.edited.clone() })
    }
}
