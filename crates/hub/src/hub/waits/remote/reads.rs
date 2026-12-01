//! As a wait ends, its record takes what it last read, frozen, and the observation goes.

use std::collections::HashMap;

use protocol::client::ApiError;
use protocol::model::{IssueNumber, PullRequestsSnapshot, Wait, WaitId, WorkspaceId};
use tracing::warn;

use super::{Arc, Hub};
use crate::github_cache::Item;
use crate::hub::observations::{WaitKey, WaitRead};
use crate::store::Store;

impl Hub {
    /// Judges the workspace's remote waits under the lock every judging and settling of waits takes, so what's kept is
    /// worked out from the newest of what each read, and a wait that ends meanwhile is settled after.
    pub(super) async fn judge_waits(
        self: &Arc<Self>,
        id: &WorkspaceId,
        revise: impl FnMut(&mut Wait) + Send + 'static,
    ) -> Vec<Wait> {
        let _judging = self.waits_judged.lock().await;
        let (id, reads) = (id.clone(), self.wait_reads());
        let changed = self.blocking(move |store| store.revise_remote_waits(Some(&id), &reads, revise)).await;
        let waits = match changed {
            Ok(waits) => waits,
            Err(e) => {
                warn!(
                    name: "wait.unjudged",
                    error = e.message,
                    "Couldn't judge waits on what was read of their pull requests"
                );
                return Vec::new();
            }
        };
        for wait in &waits {
            self.keep_wait_read(wait).await;
        }
        waits
    }

    /// Starts `wait`, or returns the one an earlier try of the same call already started.
    pub(crate) async fn start_wait(&self, wait: Wait) -> Result<Wait, ApiError> {
        let asked = wait.clone();
        let recorded = self.blocking(move |store| store.start_wait(&asked)).await?;
        if recorded.id == wait.id {
            self.keep_wait_read(&wait).await;
        }
        Ok(self.as_read(recorded))
    }

    async fn keep_wait_read(&self, wait: &Wait) {
        let Some(watch) = &wait.watch else { return };
        let of = key_of(wait);
        if wait.ended.is_some() {
            self.observation_gone::<WaitRead>(of).await;
        } else {
            let read = watch.read();
            let as_of_ms = read.observed_at_ms;
            self.observation_worked_out::<WaitRead>(of, read, as_of_ms).await;
        }
    }

    fn wait_reads(&self) -> HashMap<WaitId, protocol::model::WaitRead> {
        let kept = self.observations.kept_of::<WaitRead>().into_iter();
        let reads = kept.filter_map(|of| Some((of.wait.clone(), self.observations.value_of::<WaitRead>(&of)?)));
        reads.collect()
    }

    pub(crate) fn as_read(&self, mut wait: Wait) -> Wait {
        if wait.ended.is_some() {
            return wait;
        }
        let of = WaitKey {
            workspace_id: wait.workspace_id.clone(),
            session_id: wait.session_id.clone(),
            wait: wait.id.clone(),
        };
        if let (Some(watch), Some(read)) = (wait.watch.as_mut(), self.observations.value_of::<WaitRead>(&of)) {
            **watch = watch.recorded().with_read(read);
        }
        wait
    }

    /// Keeps in its record what each wait that has ended last read, under the lock a judging takes, so what one kept of
    /// a wait that ended meanwhile is settled too.
    pub(crate) async fn wait_reads_settled(&self) {
        let _judging = self.waits_judged.lock().await;
        let open = match self.blocking(Store::open_wait_ids).await {
            Ok(open) => open,
            Err(e) => {
                return warn!(
                    name: "wait.open_unlisted",
                    error = e.message,
                    "Couldn't list the open waits to settle what ended ones read"
                );
            }
        };
        for of in self.observations.kept_of::<WaitRead>() {
            if open.contains(&of.wait) {
                continue;
            }
            if let Some(read) = self.observations.value_of::<WaitRead>(&of) {
                let id = of.wait.clone();
                if let Err(e) = self.blocking(move |store| store.freeze_wait_read(&id, &read)).await {
                    warn!(
                        name: "wait.ended_unkept",
                        wait = %of.wait,
                        error = e.message,
                        "Couldn't keep what an ended wait last read"
                    );
                }
            }
            self.observation_gone::<WaitRead>(of).await;
        }
    }

    /// One the cache doesn't keep is left out, as it would be from a read that didn't find it.
    pub(super) fn as_kept(&self, read: &PullRequestsSnapshot) -> PullRequestsSnapshot {
        let kept = read.pull_requests.iter().filter_map(|pull_request| {
            let number = IssueNumber::try_from(pull_request.number.get()).ok()?;
            self.github_cache.pull_request(&Item::new(&pull_request.repository, number))
        });
        PullRequestsSnapshot { pull_requests: kept.collect(), ..read.clone() }
    }
}

fn key_of(wait: &Wait) -> WaitKey {
    WaitKey { workspace_id: wait.workspace_id.clone(), session_id: wait.session_id.clone(), wait: wait.id.clone() }
}
