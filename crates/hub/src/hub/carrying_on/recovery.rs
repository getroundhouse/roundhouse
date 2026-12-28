use std::collections::HashSet;
use std::sync::Arc;

use protocol::model::Workspace;
use tokio::task::JoinSet;
use tracing::Instrument as _;

use crate::hub::Hub;
use crate::spans;
use crate::store::{Store, StoreError};

/// The workspaces whose worker an earlier hub admitted, and may have left running.
pub(crate) struct LeftAtWork {
    workspaces: Vec<Workspace>,
}

impl LeftAtWork {
    pub(crate) fn read(store: &Store) -> Result<Self, StoreError> {
        let dialed: HashSet<_> = store.instances_with_dialing_workers()?.into_iter().collect();
        let mut workspaces = store.list_workspaces(false)?;
        workspaces.retain(|workspace| dialed.contains(&workspace.instance_id));
        Ok(Self { workspaces })
    }
}

impl Hub {
    /// Marks every one of them disconnected, so nothing starts another worker there. Then waits up to `before_serving`
    /// for their workers, whose terminals a client would take as ended if the hub served without them. One that takes
    /// longer is waited for while the hub serves.
    pub(crate) async fn carry_on(self: &Arc<Self>, left: LeftAtWork) {
        self.listen_for_workers().await;
        let mut waits = JoinSet::new();
        for workspace in left.workspaces {
            if self.disconnected.mark(&workspace.id, &workspace.instance_id) {
                let span = spans::workspace(&workspace.id);
                waits.spawn(self.clone().wait_for_worker(workspace).instrument(span));
            }
        }
        // Each ends once its worker's terminals are listed, which is after its workspace stops being disconnected.
        let all_back = async { while waits.join_next().await.is_some() {} };
        let _ = tokio::time::timeout(self.timers.before_serving, all_back).await;
        waits.detach_all();
    }
}
