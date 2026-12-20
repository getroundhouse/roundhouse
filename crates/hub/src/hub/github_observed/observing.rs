use std::sync::Arc;

use protocol::client::HubNotice;
use protocol::model::{Observation, RecordKey};
use tokio::sync::broadcast::error::RecvError;
use tracing::warn;

use super::chips::Chips;
use super::workspaces::Workspaces;
use crate::hub::Hub;

#[derive(Default)]
struct Observing {
    chips: Chips,
    workspaces: Workspaces,
}

impl Hub {
    pub(crate) async fn observe_github(self: Arc<Self>) {
        // Before anything is worked out, so nothing that changes after is missed.
        let mut told = self.github_cache.changes();
        let mut followers = self.followers.changes();
        let mut accounts = self.project_credentials();
        let mut feed = self.subscribe_feed();
        let Some(mut reads) = self.github_reads_ended.take() else {
            return warn!(
                name: "github.observing_twice",
                "A second task to work out GitHub's observations wasn't started, as one runs already"
            );
        };
        let mut observing = Observing::default();
        observing.all_again(&self).await;
        // What the store kept of a workspace that's gone, where it couldn't read which are there as it opened. Last, so
        // the task takes in what's followed before it waits on the database: a chip read while it waited would be told
        // as of that read first, and as current only once the task heard of the read.
        self.observations_of_no_workspace_gone().await;
        loop {
            tokio::select! {
                Ok(()) = accounts.changed() => self.forget_other_accounts_warnings().await,
                changed = followers.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    observing.follow_now(&self).await;
                }
                told_now = told.recv() => match told_now {
                    Ok(told_now) => {
                        // First, so a read kept just after something began to follow it is current, whichever the task
                        // hears of first.
                        observing.follow_now(&self).await;
                        observing.chips.told(&self, &told_now).await;
                        observing.workspaces.told(&self, &told_now).await;
                    }
                    Err(RecvError::Lagged(_)) => observing.all_again(&self).await,
                    Err(RecvError::Closed) => return,
                },
                notice = feed.recv() => match notice.as_deref() {
                    Ok(HubNotice::Workspace(workspace)) => observing.workspaces.recorded(&self, &workspace.id).await,
                    Ok(HubNotice::Observation(Observation::WorkspaceBranches { workspace_id, .. })) => {
                        observing.workspaces.recorded(&self, workspace_id).await;
                    }
                    Ok(HubNotice::Removed { record: RecordKey::Workspace { id }, .. }) => {
                        observing.workspaces.removed(id);
                    }
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => observing.all_again(&self).await,
                    Err(RecvError::Closed) => return,
                },
                ended = reads.recv() => {
                    // Ends only once the hub, which holds the queue, has gone.
                    let Some(ended) = ended else { return };
                    observing.follow_now(&self).await;
                    observing.workspaces.read_ended(&self, ended).await;
                }
            }
        }
    }
}

impl Hub {
    #[cfg(test)]
    pub(crate) async fn observe_github_once(&self) {
        Observing::default().all_again(self).await;
    }

    #[cfg(test)]
    pub(crate) async fn observe_reads_ended(&self) {
        let Some(mut reads) = self.github_reads_ended.take() else { panic!("the task has the reads") };
        let mut observing = Observing::default();
        observing.follow_now(self).await;
        while let Ok(ended) = reads.try_recv() {
            observing.workspaces.read_ended(self, ended).await;
        }
        self.github_reads_ended.give_back(reads);
    }
}

impl Observing {
    async fn follow_now(&mut self, hub: &Hub) {
        self.chips.follow_now(hub).await;
        self.workspaces.follow_now(hub).await;
    }

    async fn all_again(&mut self, hub: &Hub) {
        hub.forget_unkept_chips().await;
        hub.forget_other_accounts_warnings().await;
        self.follow_now(hub).await;
        self.chips.work_out_all(hub).await;
        self.workspaces.all_again(hub).await;
    }
}
