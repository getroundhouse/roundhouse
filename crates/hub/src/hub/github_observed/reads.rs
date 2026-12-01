use parking_lot::Mutex;
use protocol::model::{RepositoryUnseen, WorkspaceId};
use tokio::sync::mpsc;

use crate::hub::Hub;
use crate::store::now_ms;

/// A queue that loses none, since what a read heard of the repository is kept nowhere else until the task keeps it.
pub(crate) struct ReadsEnded {
    queue: mpsc::UnboundedSender<ReadEnded>,
    queued: Mutex<Option<mpsc::UnboundedReceiver<ReadEnded>>>,
}

impl Default for ReadsEnded {
    fn default() -> Self {
        let (queue, queued) = mpsc::unbounded_channel();
        Self { queue, queued: Mutex::new(Some(queued)) }
    }
}

#[derive(Debug)]
pub(super) struct ReadEnded {
    pub(super) workspace: WorkspaceId,
    pub(super) went: ReadWent,
    pub(super) heard: Heard,
    pub(super) at_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadWent {
    /// The read was made, or needed nothing of GitHub, such as of a branch pushed nowhere.
    Read,
    Failed,
    /// It was due and wasn't made, as when GitHub's limit holds it back, so nothing needs working out again.
    HeldBack,
    /// A read just before found what it asked, and only the worktree's uncommitted files were counted again.
    Recounted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Unseen(RepositoryUnseen),
    Seen,
    /// Nothing was heard of the repository, as from a read that failed otherwise, or GitHub showing none while there's
    /// no default to say it of.
    Nothing,
}

impl ReadsEnded {
    pub(super) fn take(&self) -> Option<mpsc::UnboundedReceiver<ReadEnded>> {
        self.queued.lock().take()
    }

    #[cfg(test)]
    pub(super) fn give_back(&self, queued: mpsc::UnboundedReceiver<ReadEnded>) {
        *self.queued.lock() = Some(queued);
    }
}

impl Hub {
    pub(crate) fn github_read_ended(&self, workspace: &WorkspaceId, went: ReadWent, heard: Heard) {
        let ended = ReadEnded { workspace: workspace.clone(), went, heard, at_ms: now_ms() };
        // Fails only once the task's end is dropped, as the hub stops, which leaves nobody to tell.
        let _ = self.github_reads_ended.queue.send(ended);
    }
}
