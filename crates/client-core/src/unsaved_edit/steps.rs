//! What an [`UnsavedEdit`](super::UnsavedEdit) says: what to do next, and how it stands.

use protocol::model::FileVersion;

use super::{Ticket, ToMerge, ToSave};

/// Something for the caller to do, in order.
#[derive(Debug)]
pub enum Step {
    /// Make the save off the thread that draws, send it, and give its reply to
    /// [`UnsavedEdit::saved`](super::UnsavedEdit::saved).
    Save(ToSave),
    /// Make the merge off the thread that draws, with what puts it in the lines, and give it to
    /// [`UnsavedEdit::merged`](super::UnsavedEdit::merged).
    Merge(ToMerge),
    /// Read the file, and give what's read to [`UnsavedEdit::read`](super::UnsavedEdit::read) with this ticket.
    Read(Ticket),
    /// The file isn't text now, and the lines can go for what the read says in their place, since nothing typed is
    /// lost.
    LetGo,
    /// No save is out or wanted any more, as [`UnsavedEdit::finish`](super::UnsavedEdit::finish) asked to be told.
    Finished,
}

/// What an input makes of the edit, to do in order.
#[must_use]
#[derive(Debug, Default)]
pub struct Steps(pub(super) Vec<Step>);

impl IntoIterator for Steps {
    type IntoIter = std::vec::IntoIter<Step>;
    type Item = Step;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl Steps {
    pub(super) fn push(&mut self, step: Step) {
        self.0.push(step);
    }
}

/// What a merge given back made of the edit.
#[must_use]
#[derive(Debug)]
pub struct Landed {
    /// Whether to put the merge in the lines, with what was made with it. Otherwise it's passed over.
    pub put_in: bool,
    pub then: Steps,
    /// The read whose text the edit has taken in, merged or clashing, so what it knows of the file is from that read.
    /// `None` where it took no read's text, as when a choice made meanwhile drops the read's merge.
    pub read: Option<ReadIn>,
}

/// A read of the file whose text the edit takes in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadIn {
    /// The version the read gave its text, which is what the edit knows of the file once it's taken in. `None` where
    /// the read gave none, as through a link.
    pub version: Option<FileVersion>,
}

/// How the edit stands, for its file's bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State<'a> {
    Saved,
    NotSaved,
    /// A save is out.
    Saving,
    /// Nothing is saved until the person chooses, with [`Choice`].
    Blocked(Blocked<'a>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked<'a> {
    /// The file changed in the worktree where the person typed.
    Clash,
    /// A save failed, worded to say why.
    Failed(&'a str),
}

/// The person's choice of how to go on from what blocks the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Save what they typed: over the file's newer text in a clash, and as it was tried after a failure.
    SaveMine,
    /// Drop what they typed for the file: its newer text in a clash, and the text last read after a failure.
    DropMine,
}
