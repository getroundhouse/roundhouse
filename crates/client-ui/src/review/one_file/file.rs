use gpui_kit::Task;
use protocol::model::{ChangeStatus, ChangedFileAt, CommitId, FileVersion};

use crate::patch::FilePatch;
use crate::review::ChangedEntry;
use crate::review::listed::Diffed;

/// One file's diff of it is read again only when this changes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Key {
    pub(super) at: ChangedFileAt,
    pub(super) source: Source,
    pub(super) status: Option<ChangeStatus>,
    pub(super) from: Option<String>,
    pub(super) version: Option<FileVersion>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Source {
    Watched(Option<CommitId>),
    Compared { base: CommitId, tip: Option<CommitId> },
}

pub(in crate::review) struct OneFile {
    pub(super) entry: ChangedEntry,
    pub(super) key: Key,
    pub(super) read: Read,
}

pub(super) enum Read {
    /// What was read of it before shows meanwhile.
    Reading {
        _task: Task<()>,
        previous: Option<Taken>,
    },
    Taken(Taken),
    /// It's read again with the next summary, or the next moment that reads the changes.
    Failed {
        previous: Option<Taken>,
    },
}

#[derive(Clone, Debug)]
pub(in crate::review) enum Taken {
    /// `base` is the commit what the patch leaves out is read from.
    Patch { patch: FilePatch, base: CommitId },
    /// The worktree changes nothing at its path now.
    Unchanged,
}

impl OneFile {
    pub(in crate::review) fn of(&self, entry: &ChangedEntry) -> bool {
        self.entry == *entry
    }

    pub(in crate::review) fn diffed(&self) -> Diffed<'_> {
        match &self.read {
            Read::Taken(taken)
            | Read::Reading { previous: Some(taken), .. }
            | Read::Failed { previous: Some(taken) } => taken.diffed(),
            Read::Reading { previous: None, .. } => Diffed::Loading,
            Read::Failed { previous: None } => Diffed::Failed,
        }
    }

    pub(in crate::review) fn base_commit(&self) -> Option<&CommitId> {
        match self.shown()? {
            Taken::Patch { base, .. } => Some(base),
            Taken::Unchanged => None,
        }
    }

    pub(super) fn shown(&self) -> Option<&Taken> {
        match &self.read {
            Read::Taken(taken) => Some(taken),
            Read::Reading { previous, .. } | Read::Failed { previous } => previous.as_ref(),
        }
    }
}

impl Taken {
    fn diffed(&self) -> Diffed<'_> {
        match self {
            Taken::Patch { patch, .. } => Diffed::Patch(patch),
            Taken::Unchanged => Diffed::Unchanged,
        }
    }
}
