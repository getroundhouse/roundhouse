use std::sync::Arc;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::model::WorkspaceId;
use protocol::worker::SummarizeChanges;
use tracing::{debug, warn};

use crate::hub::Hub;
use crate::hub::observations::WorkspaceLines;
use crate::jobs::{JobKind, Limits, step, uncut};
use crate::store::now_ms;
use crate::worker_link::WorkerLink;

/// Git sums up even a large worktree's changes in a second or two, so a worker that takes this long is stuck, and a
/// call left waiting on it would keep its worker from being replaced.
const READ: Limits = Limits { work: Duration::from_secs(30), after: Duration::from_secs(10) };

impl Hub {
    /// Reads the workspace's lines after a turn, only from a worker it has, since a read nobody waits on starts none.
    pub(crate) fn read_lines_after_turn(self: &Arc<Self>, id: &WorkspaceId) {
        if let Some(link) = self.existing_worker(id) {
            self.read_lines(id, &link);
        }
    }

    /// One asked for while a read runs runs once more after it, however often it was asked for, since the read under
    /// way may have begun before the change. Not while its worker watches the worktree, which sends them as they
    /// change.
    pub(crate) fn read_lines(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        if self.observation_is_kept_current::<WorkspaceLines>(id) {
            return;
        }
        let (hub, link, of) = (self.clone(), link.clone(), id.clone());
        let work = async move { hub.read_lines_once(&of, &link).await };
        // A read cut short leaves what's kept as it was, as one that fails does.
        let after = |_| std::future::ready(());
        if let Err(not) = self.line_reads.start(JobKind::ReadWorkspaceChanges, id.clone(), READ, work, after) {
            debug!(
                name: "changes.read_unstarted",
                workspace_id = %id,
                ?not,
                "A read of the workspace's changes didn't start"
            );
        }
    }

    async fn read_lines_once(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        step("reading the workspace's record");
        let Ok(ready) = self.ready_workspace(id).await else { return };
        let read_at_ms = now_ms();
        let asked = SummarizeChanges { path: ready.path().to_owned(), base_ref: ready.workspace().base_ref.clone() };
        step(format!("asking {link} to sum up its changes"));
        let summary = match link.call(asked).await {
            Ok(summary) => summary,
            // A worker from before the request, which the hub replaces once nothing in its workspace is at work.
            Err(e) if e.code == ErrorCode::Unsupported => {
                return debug!(
                    name: "changes.unsupported",
                    workspace_id = %id,
                    error = e.message,
                    "The worker can't sum up its changes"
                );
            }
            Err(e) => {
                return warn!(
                    name: "changes.lines_unread",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't read the lines the workspace adds and removes"
                );
            }
        };
        // Only from the workspace's worker still, which one replaced while it read isn't.
        let (hub, id, link) = (self.clone(), id.clone(), link.clone());
        uncut(async move {
            if let Some(word) = hub.worker_word(&id, &link) {
                hub.changes_read(&id, &word, summary, read_at_ms).await;
            }
        })
        .await;
    }
}
