//! What's slow about an edit: diffing two texts, which can take as long as half a second for a text rewritten whole.
//! Each is a value made of the texts it needs, so a caller makes it off the thread that draws, and gives what it makes
//! back to the [`UnsavedEdit`](super::UnsavedEdit) it came from.

use std::sync::Arc;

use patching::Patch;
use protocol::model::TextHash;

use super::{ReadIn, Ticket};

/// Pass this to [`crate::Hub::save_edit`] to build and send the patch off the UI thread.
#[derive(Clone, Debug)]
pub struct ToSave {
    pub(super) ticket: Ticket,
    pub(super) read: Arc<str>,
    pub(super) sent: Arc<str>,
}

/// What to send as a `WorkspaceFilePatch`, and `ticket`, which its reply is given to
/// [`UnsavedEdit::saved`](super::UnsavedEdit::saved) with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Save {
    pub(crate) patch: String,
    pub(crate) made_from: TextHash,
    pub(crate) ticket: Ticket,
}

impl ToSave {
    /// What its reply is given to [`UnsavedEdit::saved`](super::UnsavedEdit::saved) with.
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    pub(crate) fn made(self) -> Save {
        let Some(patch) = Patch::between(&self.read, &self.sent) else {
            unreachable!("a save is made only of an edit that changed something")
        };
        Save { patch: patch.to_string(), made_from: TextHash::of(&self.read), ticket: self.ticket }
    }
}

/// A newer text of the file, and what the edit becomes over it, which [`ToMerge::made`] works out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToMerge {
    /// Which job it is, so only the newest is taken.
    pub(super) job: Ticket,
    /// The read it's of, if it's of one rather than of a choice.
    pub(super) of: Option<OfRead>,
    pub(super) way: Way,
    /// The text the edit was made from.
    pub(super) made_from: Arc<str>,
    pub(super) edited: Arc<str>,
    pub(super) text: Arc<str>,
}

/// A read of the file, as a merge of its text knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OfRead {
    pub(super) ticket: Ticket,
    pub(super) read: ReadIn,
}

/// What the edit becomes over the newer text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// What's typed and the newer text's changes, merged over the text the edit was made from, or a clash.
    Merge,
    /// The newer text, with what's typed dropped.
    Take,
    /// What's typed, kept over the newer text's changes where they clash, with the rest of them, to save.
    Over,
}

/// [`ToMerge`] made: what the edit becomes over the newer text, or `None` where they clash.
#[derive(Clone, Debug)]
pub struct Merge {
    pub(super) of: ToMerge,
    pub(super) merged: Option<Arc<str>>,
}

impl ToMerge {
    pub fn made(self) -> Merge {
        let merged = match self.way {
            Way::Take => Some(self.text.clone()),
            Way::Over => Some(patching::kept_over(&self.made_from, &self.text, &self.edited).into()),
            Way::Merge => patching::merged(&self.made_from, &self.text, &self.edited).map(Into::into),
        };
        Merge { of: self, merged }
    }
}

impl Merge {
    /// The edit as it is once the merge is put in, as an editor showing it puts it in. `None` where they clash.
    pub fn merged(&self) -> Option<&str> {
        self.merged.as_deref()
    }

    /// The edit as the merge was made from it, which an editor shows unless the person typed since.
    pub fn edited(&self) -> &str {
        &self.of.edited
    }
}
