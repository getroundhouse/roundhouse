//! What's slow about an edit: diffing two texts, which can take as long as half a second for a text rewritten whole.
//! Each is a value made of the texts it needs, so a caller makes it off the thread that draws, and gives what it makes
//! back to the [`UnsavedEdit`](super::UnsavedEdit) it came from.

use std::io;
use std::sync::Arc;

use patching::Patch;
use protocol::client::files::WorkspaceFilePatch;
use protocol::model::{FilePatched, FilePath, TextHash, WorkspaceId};

use super::edit::Block;
use super::{ReadIn, Ticket, UnsavedEdit};
use crate::runtime::AppTasks;
use crate::{Hub, Result};

#[derive(Debug)]
pub struct ToSave {
    pub(super) ticket: Ticket,
    pub(super) read: Arc<str>,
    pub(super) sent: Arc<str>,
}

impl UnsavedEdit {
    /// Registers preparation and one blocking JSON call on the current connection before returning.
    /// Dropping the observer leaves the app responsible for both, even after the view closes.
    /// No work starts for a stale ticket or a follow-up on a different connection.
    pub fn submit(
        &mut self,
        save: ToSave,
        tasks: &AppTasks,
        hub: &Hub,
        id: WorkspaceId,
        path: FilePath,
    ) -> Option<impl Future<Output = (Ticket, Result<FilePatched>)> + use<>> {
        let ticket = save.ticket;
        if self.saving.as_ref()?.ticket != ticket {
            return None;
        }
        let (round, connection) = hub.connection_round();
        let origin = *self.origin.get_or_insert(round);
        let Some(connection) = connection.filter(|_| origin == round) else {
            self.saving = None;
            self.origin = None;
            self.block = Some(Block::Failed("The connection changed before the file could be saved.".into()));
            return None;
        };

        // Each editor queues at most one job and coalesces later requests until it finishes.
        let result = tasks.submit(async move {
            let permit = connection.file_save_permit().await;
            tokio::task::spawn_blocking(move || {
                let _permit = permit;
                connection.call(save.request(id, path))
            })
            .await
            .map_err(io::Error::other)?
        });
        Some(async move { (ticket, result.await.unwrap_or_else(|e| Err(io::Error::other(e).into()))) })
    }
}

impl ToSave {
    pub(super) fn request(self, id: WorkspaceId, path: FilePath) -> WorkspaceFilePatch {
        let Some(hunks) = Patch::between(&self.read, &self.sent) else {
            unreachable!("a save is made only of an edit that changed something")
        };
        WorkspaceFilePatch { id, path, patch: hunks.to_string(), made_from: TextHash::of(&self.read) }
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
