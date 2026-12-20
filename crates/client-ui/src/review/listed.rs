use protocol::model::{ChangeSummary, CommitId};

use super::Review;
use super::listing::ChangedEntry;
use super::one_file::OneFile;
use crate::patch::FilePatch;

#[derive(Debug)]
pub(super) struct Summary {
    /// Current or as of an earlier read. `None` while the hub's summary isn't known, which lists nothing. The files it
    /// leaves out aren't read, so only how many there are shows.
    pub(super) summarized: Option<ChangeSummary>,
    pub(super) file: Option<OneFile>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Diffed<'a> {
    Loading,
    /// The file's diff as read last, which shows while it's read again.
    Patch(&'a FilePatch),
    Unchanged,
    /// The file's diff couldn't be read, and hadn't been before. It's read again with the next summary, or the next
    /// moment that reads the changes.
    Failed,
    /// The file's name isn't UTF-8, as the summary marks it, so the name it gives, with those bytes replaced, names no
    /// file, and nothing is read.
    NameNotUtf8,
}

impl<'a> Diffed<'a> {
    pub const LOADING: &str = "Loading…";

    /// The patch or what to show in its place.
    pub fn patch(self) -> Result<&'a FilePatch, &'static str> {
        match self {
            Self::Patch(file) => Ok(file),
            Self::Loading => Err(Self::LOADING),
            Self::Unchanged => Err("This file has no changes now"),
            Self::Failed => Err("Couldn't read this file's changes"),
            Self::NameNotUtf8 => Err("This file's name isn't valid UTF-8, so its changes can't be shown"),
        }
    }
}

impl Review {
    /// One that hasn't been read couldn't be while the worktree can't be read, since nothing is.
    pub fn diffed(&self) -> Diffed<'_> {
        let unread = if self.worktree_readable { Diffed::Loading } else { Diffed::Failed };
        let Some(entry) = &self.diffed else { return Diffed::Loading };
        if self.names_no_file(entry) {
            return Diffed::NameNotUtf8;
        }
        match self.listed.as_ref().and_then(|listed| listed.file.as_ref()) {
            Some(file) if file.of(entry) => file.diffed(),
            Some(_) | None => unread,
        }
    }

    pub(super) fn names_no_file(&self, entry: &ChangedEntry) -> bool {
        let Some(summarized) = self.listed.as_ref().and_then(|listed| listed.summarized.as_ref()) else { return false };
        entry.in_summary(summarized).is_some_and(|file| file.name_not_utf8)
    }

    /// `None` once it no longer changes anything, and until it's read.
    pub fn file(&self) -> Option<&FilePatch> {
        self.diffed().patch().ok()
    }

    pub fn file_against(&self) -> Option<(&FilePatch, &CommitId)> {
        let file = self.file()?;
        Some((file, self.listed.as_ref()?.file.as_ref()?.base_commit()?))
    }

    /// What the diff leaves out of the file is read from it. `None` until the changes are listed.
    pub fn base_commit(&self) -> Option<&CommitId> {
        let listed = self.listed.as_ref()?;
        let read = listed.file.as_ref().and_then(OneFile::base_commit);
        read.or(listed.summarized.as_ref().map(|summarized| &summarized.base_commit))
    }
}
