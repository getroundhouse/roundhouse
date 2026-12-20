//! As a follow ends, its record takes what it last read, frozen, and the observation goes.

use std::collections::HashMap;

use protocol::client::ApiError;
use protocol::model::{
    Follow, FollowId, FollowNews, FollowOf, IssueNumber, PullRequestFollow, PullRequestsSnapshot, ToldBy, WorkspaceId,
};
use tracing::warn;

use super::{Arc, Hub};
use crate::github_cache::Item;
use crate::hub::observations::{WaitKey, WaitRead};
use crate::store::{Judged, Store, Told};

impl Hub {
    /// Judges the workspace's remote follows under the lock every judging and settling of follows takes, so what's kept
    /// is worked out from the newest of what each read, and a follow that ends meanwhile is settled after.
    /// `revise` gives the news each follow it judges tells, keeping what it has told beside it.
    pub(super) async fn judge_follows(
        self: &Arc<Self>,
        id: &WorkspaceId,
        revise: impl FnMut(&mut Follow, &mut Told) -> Vec<FollowNews> + Send + 'static,
    ) -> Judged {
        let _judging = self.follows_judged.lock().await;
        let (id, reads) = (id.clone(), self.wait_reads());
        let judged = match self.blocking(move |store| store.revise_remote_follows(Some(&id), &reads, revise)).await {
            Ok(judged) => judged,
            Err(e) => {
                warn!(
                    name: "wait.unjudged",
                    error = e.message,
                    "Couldn't judge waits on what was read of their pull requests"
                );
                return Judged::default();
            }
        };
        for follow in &judged.changed {
            self.keep_wait_read(follow).await;
        }
        judged
    }

    /// Starts `follow`, or returns the one an earlier try of the same call already started.
    pub(crate) async fn start_follow(&self, follow: Follow) -> Result<Follow, ApiError> {
        let asked = follow.clone();
        let recorded = self.blocking(move |store| store.start_follow(&asked)).await?;
        if recorded.id == follow.id {
            self.keep_wait_read(&follow).await;
            // Work that goes on with no agent running, as long as it's open.
            if recorded.told_by == ToldBy::Queue && recorded.ended.is_none() {
                self.work_changed();
            }
        }
        Ok(self.as_read(recorded))
    }

    pub(super) async fn keep_wait_read(&self, follow: &Follow) {
        let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &follow.of else { return };
        let of = key_of(follow);
        if follow.ended.is_some() {
            self.observation_gone::<WaitRead>(of).await;
        } else {
            let read = watch.read();
            let as_of_ms = read.observed_at_ms;
            self.observation_worked_out::<WaitRead>(of, read, as_of_ms).await;
        }
    }

    fn wait_reads(&self) -> HashMap<FollowId, protocol::model::WaitRead> {
        let kept = self.observations.kept_of::<WaitRead>().into_iter();
        let reads = kept.filter_map(|of| Some((of.wait.clone(), self.observations.value_of::<WaitRead>(&of)?)));
        reads.collect()
    }

    pub(crate) fn as_read(&self, mut follow: Follow) -> Follow {
        if follow.ended.is_some() {
            return follow;
        }
        let of = WaitKey {
            workspace_id: follow.workspace_id.clone(),
            session_id: follow.session_id.clone(),
            wait: follow.id.clone(),
        };
        if let FollowOf::PullRequests(PullRequestFollow { watch: Some(watch), .. }) = &mut follow.of
            && let Some(read) = self.observations.value_of::<WaitRead>(&of)
        {
            **watch = watch.recorded().with_read(read);
        }
        follow
    }

    /// Keeps in its record what each follow that has ended last read, under the lock a judging takes, so what one kept
    /// of a follow that ended meanwhile is settled too.
    pub(crate) async fn wait_reads_settled(&self) {
        let _judging = self.follows_judged.lock().await;
        let open = match self.blocking(Store::open_follow_ids).await {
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

fn key_of(follow: &Follow) -> WaitKey {
    WaitKey {
        workspace_id: follow.workspace_id.clone(),
        session_id: follow.session_id.clone(),
        wait: follow.id.clone(),
    }
}
