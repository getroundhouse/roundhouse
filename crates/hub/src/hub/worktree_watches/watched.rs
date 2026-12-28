use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{ChangeSummary, WorkspaceId};
use protocol::worker::worktree_watches::WorktreeWatchesClient;
use protocol::worker::{SummarizeChanges, WatchBranches};
use tokio::sync::oneshot;

use super::readings::Readings;
use crate::hub::Hub;
use crate::hub::observations::{Keeper, WorkspaceBranches, WorkspaceChanges, WorkspaceLines};
use crate::worker_link::WorkerLink;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Watched {
    Branches { path: String },
    Changes { path: String, base_ref: Option<String> },
}

impl Hub {
    /// Keeps what the watch says until it's stopped. What it kept current isn't from then on. An error says why it
    /// ended any other way.
    pub(super) async fn follow_watch(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        watched: &Watched,
        stopped: oneshot::Receiver<()>,
    ) -> Result<(), ApiError> {
        // Before it opens, so its first reading is current.
        self.watch_keeps(id, link, watched).await;
        let followed = self.take_readings(id, link, watched, stopped).await;
        self.watch_lets_go(id, link, watched).await;
        followed
    }

    async fn take_readings(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        watched: &Watched,
        stopped: oneshot::Receiver<()>,
    ) -> Result<(), ApiError> {
        let client = link.service::<WorktreeWatchesClient>()?;
        match watched {
            Watched::Branches { path } => {
                let mut readings = Readings::new(client.branches(WatchBranches { path: path.clone() }), stopped);
                while let Some(branches) = readings.next().await? {
                    let Some(branches) = branches else { continue };
                    if let Some(word) = self.worker_word(id, link) {
                        self.branches_read(id, &word, branches).await;
                        // A checkout, a rebase or a reset can change what the worktree adds and removes against its
                        // base.
                        self.read_lines(id, link);
                    }
                }
            }
            Watched::Changes { path, base_ref } => {
                let asked = SummarizeChanges { path: path.clone(), base_ref: base_ref.clone() };
                let mut readings = Readings::new(client.changes(asked), stopped);
                while let Some(summary) = readings.next().await? {
                    self.changes_said(id, link, summary).await;
                }
            }
        }
        Ok(())
    }

    async fn changes_said(&self, id: &WorkspaceId, link: &Arc<WorkerLink>, summary: Option<ChangeSummary>) {
        let read_at_ms = self.now_ms();
        let Some(word) = self.worker_word(id, link) else { return };
        // One that arrives as its worktree goes says nothing of the workspace any more.
        if self.ready_workspace(id).await.is_err() {
            return;
        }
        if let Some(summary) = summary {
            self.changes_read(id, &word, summary, read_at_ms).await;
        } else {
            word.unreadable::<WorkspaceLines>(id.clone()).await;
            word.unreadable::<WorkspaceChanges>(id.clone()).await;
        }
    }

    async fn watch_keeps(&self, id: &WorkspaceId, link: &Arc<WorkerLink>, watched: &Watched) {
        let Some(word) = self.worker_word(id, link) else { return };
        match watched {
            Watched::Branches { .. } => {
                word.keeps::<WorkspaceBranches>(id.clone()).await;
            }
            Watched::Changes { .. } => {
                word.keeps::<WorkspaceLines>(id.clone()).await;
                word.keeps::<WorkspaceChanges>(id.clone()).await;
            }
        }
    }

    async fn watch_lets_go(&self, id: &WorkspaceId, link: &Arc<WorkerLink>, watched: &Watched) {
        let (keeper, at_ms) = (Keeper::Worker(link.id()), self.now_ms());
        match watched {
            Watched::Branches { .. } => {
                self.observation_no_longer_kept_by::<WorkspaceBranches>(id.clone(), keeper, at_ms).await;
            }
            Watched::Changes { .. } => {
                self.observation_no_longer_kept_by::<WorkspaceLines>(id.clone(), keeper, at_ms).await;
                self.observation_no_longer_kept_by::<WorkspaceChanges>(id.clone(), keeper, at_ms).await;
            }
        }
    }
}
