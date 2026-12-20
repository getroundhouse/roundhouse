use std::sync::Arc;

use protocol::client::ErrorCode;
use protocol::model::WorkspaceId;
use protocol::worker::{WatchChanges, WorkerFrame};
use tracing::{Instrument as _, debug, warn};

use super::watches::{Answer, Told, Turn};
use crate::hub::observations::{Keeper, WorkspaceChanges, WorkspaceLines};
use crate::hub::{Followed, Hub};
use crate::spans;
use crate::worker_link::{WorkerLink, WorkerLinkId};

impl Hub {
    /// The worker answers at once and sends what it sees after, so it's given only so long, since a call left waiting
    /// on it would hold the workspace's turn to be told, and keep its worker from being replaced.
    pub(crate) async fn changes_watching(self: &Arc<Self>, id: &WorkspaceId) {
        let told = self.changes_watches.turn(id).await;
        self.tell_watching(id, told).await;
    }

    /// Tells the workspace's worker whether to watch its changes, on a spawned task, unless a telling is waiting for
    /// its turn already.
    pub(crate) fn changes_watching_soon(self: &Arc<Self>, id: &WorkspaceId) {
        // Spawning panics outside a runtime, and nothing stops a following being dropped outside one.
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let Some(asked) = self.changes_watches.asked(id) else { return };
        let (hub, id) = (self.clone(), id.clone());
        let span = spans::workspace(&id);
        runtime.spawn(
            async move {
                let told = hub.changes_watches.asked_turn(&id, asked).await;
                hub.tell_watching(&id, told).await;
            }
            .instrument(span),
        );
    }

    async fn tell_watching(self: &Arc<Self>, id: &WorkspaceId, mut told: Turn<'_>) {
        // Read in its turn, so what's told last is what's so.
        let followed = self.followers.follows(&Followed::Workspace(id.clone()));
        let ready = if followed { self.ready_workspace(id).await.ok() } else { None };
        let link = self.running_worker(id);
        let (Some(ready), Some(link)) = (ready, link) else {
            self.stop_watching(id, &mut told).await;
            return;
        };
        let base_ref = ready.workspace().base_ref.clone();
        if let Some(was) = told.as_ref().filter(|was| was.link == link.id) {
            match was.answer {
                Answer::Refused => return,
                Answer::Watching if was.base_ref == base_ref => return,
                Answer::Watching | Answer::Late => {}
            }
        }
        // Before it's asked, so its first summary, which may come before the reply, is current.
        self.changes_kept_current(id, &link).await;
        let asked = WatchChanges {
            path: ready.path().to_owned(),
            base_ref: base_ref.clone(),
            watching: true,
            report_failures: true,
        };
        match link.call_at_once(asked).await {
            Ok(Ok(())) => *told = Some(Told { link: link.id, base_ref, answer: Answer::Watching }),
            // A worker from before the request, which the hub replaces once nothing in its workspace is at work, and
            // whose summary is read once now instead, and as each turn ends.
            Ok(Err(e)) if e.code == ErrorCode::Unsupported => {
                debug!(
                    name: "changes.watch_unsupported",
                    workspace_id = %id,
                    error = e.message,
                    "A worker can't watch its worktree"
                );
                *told = Some(Told { link: link.id, base_ref, answer: Answer::Refused });
                self.changes_let_go(id, link.id).await;
                self.read_lines(id, &link);
            }
            Ok(Err(e)) => {
                warn!(
                    name: "changes.watch_refused",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't ask a worker to watch its worktree"
                );
                *told = None;
                self.changes_let_go(id, link.id).await;
            }
            Err(late) => {
                warn!(
                    name: "changes.watch_late",
                    workspace_id = %id,
                    error = %late,
                    "A worker asked to watch its worktree answered too late"
                );
                *told = Some(Told { link: link.id, base_ref, answer: Answer::Late });
                self.changes_let_go(id, link.id).await;
            }
        }
    }

    pub(crate) async fn changes_watcher_gone(&self, id: &WorkspaceId, link: &WorkerLink) {
        let mut told = self.changes_watches.turn(id).await;
        if told.as_ref().is_some_and(|was| was.link == link.id) {
            *told = None;
        }
    }

    pub(crate) async fn changes_frame(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        frame: WorkerFrame,
    ) -> Option<WorkerFrame> {
        let WorkerFrame::Changes { path, summary } = frame else { return Some(frame) };
        let read_at_ms = self.now_ms();
        let word = self.worker_word(id, link)?;
        if self.ready_workspace(id).await.is_ok_and(|ready| ready.path() == path) {
            if let Some(summary) = summary {
                self.changes_read(id, &word, summary, read_at_ms).await;
            } else {
                word.unreadable::<WorkspaceLines>(id.clone()).await;
                word.unreadable::<WorkspaceChanges>(id.clone()).await;
            }
        }
        None
    }

    /// A worker that refused is left as it was, so it isn't asked again once the workspace is followed again.
    async fn stop_watching(&self, id: &WorkspaceId, told: &mut Turn<'_>) {
        let Some(was) = told.take_if(|was| was.answer != Answer::Refused) else { return };
        self.changes_let_go(id, was.link).await;
        let Some(link) = self.running_worker(id).filter(|link| link.id == was.link) else { return };
        let Ok(ready) = self.workspace(id).await.map(|workspace| workspace.path) else { return };
        let Some(path) = ready else { return };
        let stop = WatchChanges { path, base_ref: was.base_ref, watching: false, report_failures: false };
        match link.call_at_once(stop).await.unwrap_or_else(|late| Err(late.into())) {
            Ok(()) => {}
            Err(e) if e.code == ErrorCode::NotFound => {}
            Err(e) => {
                debug!(
                    name: "changes.unwatch_untold",
                    workspace_id = %id,
                    error = e.message,
                    "Couldn't tell the worker to stop watching its worktree"
                );
            }
        }
    }

    async fn changes_kept_current(&self, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        let Some(word) = self.worker_word(id, link) else { return };
        word.keeps::<WorkspaceLines>(id.clone()).await;
        word.keeps::<WorkspaceChanges>(id.clone()).await;
    }

    async fn changes_let_go(&self, id: &WorkspaceId, link: WorkerLinkId) {
        let (keeper, at_ms) = (Keeper::Worker(link), self.now_ms());
        self.observation_no_longer_kept_by::<WorkspaceLines>(id.clone(), keeper, at_ms).await;
        self.observation_no_longer_kept_by::<WorkspaceChanges>(id.clone(), keeper, at_ms).await;
    }
}
