use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use protocol::client::ApiError;
use protocol::model::WorkspaceId;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::{Instrument as _, debug};

use super::watched::Watched;
use crate::hub::ready::ReadyWorkspace;
use crate::hub::{Followed, Hub};
use crate::spans;
use crate::worker_link::WorkerLink;

/// A worker ends a watch as it starts removing the worktree, which can be refused.
const AGAIN_AFTER: Duration = Duration::from_secs(1);

struct Watch {
    /// Dropped to stop it.
    stop: oneshot::Sender<()>,
    /// Ends once it has let go of what it kept.
    task: JoinHandle<()>,
}

impl Hub {
    /// Has the workspace's worker watch what's wanted now, if it has one.
    pub(in crate::hub) fn watches_changed(&self, id: &WorkspaceId) {
        if let Some(link) = self.running_worker(id) {
            link.state().watches_changed.notify_one();
        }
    }

    /// Keeps the watches wanted on this link, from now until it closes. One that isn't ready has none yet.
    pub(in crate::hub) fn worktree_taken_up(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        let (hub, id, link) = (self.clone(), id.clone(), link.clone());
        let span = spans::workspace(&id);
        tokio::spawn(async move { hub.keep_watching(&id, &link).await }.instrument(span));
    }

    async fn keep_watching(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>) {
        let mut watches = HashMap::new();
        loop {
            match self.watches_wanted(id).await {
                Ok(wanted) => self.watch_only(id, link, &mut watches, wanted).await,
                Err(e) => {
                    debug!(
                        name: "worktree.watches_undecided",
                        workspace_id = %id,
                        error = e.message,
                        "Couldn't tell what to watch of a workspace's worktrees"
                    );
                }
            }
            tokio::select! {
                _ = link.closed() => return,
                () = link.state().watches_changed.notified() => {}
            }
        }
    }

    pub(super) async fn watches_wanted(&self, id: &WorkspaceId) -> Result<HashSet<Watched>, ApiError> {
        let workspace = self.workspace(id).await?;
        let Ok(ready) = ReadyWorkspace::new(workspace) else { return Ok(HashSet::new()) };
        let path = ready.path().to_owned();
        let mut wanted = HashSet::from([Watched::Branches { path: path.clone() }]);
        if self.followers.follows(&Followed::Workspace(id.clone())) {
            wanted.insert(Watched::Changes { path, base_ref: ready.workspace().base_ref.clone() });
        }
        Ok(wanted)
    }

    async fn watch_only(
        self: &Arc<Self>,
        id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        watches: &mut HashMap<Watched, Watch>,
        wanted: HashSet<Watched>,
    ) {
        let over: Vec<_> =
            watches.extract_if(|watched, watch| !wanted.contains(watched) || watch.stop.is_closed()).collect();
        for (_, Watch { stop, task }) in over {
            drop(stop);
            // Before another starts, so this doesn't let go of what that keeps.
            let _ = task.await;
        }
        for watched in wanted {
            watches.entry(watched).or_insert_with_key(|watched| self.start_watch(id, link, watched.clone()));
        }
    }

    #[expect(clippy::disallowed_methods, reason = "how soon a watch that ended is opened again")]
    fn start_watch(self: &Arc<Self>, id: &WorkspaceId, link: &Arc<WorkerLink>, watched: Watched) -> Watch {
        let (stop, stopped) = oneshot::channel();
        let (hub, id, link) = (self.clone(), id.clone(), link.clone());
        let watching = async move {
            let Err(e) = hub.follow_watch(&id, &link, &watched, stopped).await else { return };
            debug!(name: "worktree.watch_ended", ?watched, error = e.message, "A worker's watch of a worktree ended");
            tokio::select! {
                _ = link.closed() => {}
                () = tokio::time::sleep(AGAIN_AFTER) => link.state().watches_changed.notify_one(),
            }
        };
        Watch { stop, task: tokio::spawn(watching.in_current_span()) }
    }
}
