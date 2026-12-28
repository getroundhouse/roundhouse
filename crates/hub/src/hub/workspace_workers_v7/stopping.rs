use std::pin::pin;
use std::time::Duration;

use protocol::model::Workspace;
use providers::WorkerReach;
use tokio::time::{Instant, timeout, timeout_at};
use tracing::warn;

use crate::hub::Hub;
use crate::hub::worker_links_v7::InstanceWorker;

/// A start that's given up on is dropped at once, so this only keeps whatever else has the gate from holding up a stop.
const LETS_GO_WITHIN: Duration = Duration::from_secs(3);

impl Hub {
    /// The workspaces that may have a Worker 7, for a hub that's stopping to end. No more are started or taken up. Any
    /// other instance's connection closes, since whatever started its worker ends it.
    pub(in crate::hub) async fn refuse_workers_v7(&self) -> Vec<(Workspace, InstanceWorker)> {
        let mut instances = self.worker_v7.refuse();
        if instances.is_empty() {
            return Vec::new();
        }
        let workspaces = self.blocking(|store| store.list_workspaces(false)).await.unwrap_or_else(|e| {
            warn!(name: "workspace_worker.unlisted", error = e.message, "Couldn't list the workspaces to end workers of");
            Vec::new()
        });
        let ending = workspaces.into_iter().filter_map(|workspace| {
            let worker = instances.remove(&workspace.instance_id)?;
            Some((workspace, worker))
        });
        let ending = ending.collect();
        for worker in instances.values() {
            worker.disconnect();
        }
        ending
    }

    /// Asks the worker to stop first, so it ends what it runs. What its sessions did as they ended is recorded until it
    /// closes the connection, or until `deadline`. Then its provider ends it, since neither an answer nor a closed
    /// connection shows that it has exited, or how any prompt or session ended.
    pub(in crate::hub) async fn stop_worker_v7(
        &self,
        workspace: &Workspace,
        mut worker: InstanceWorker,
        deadline: Instant,
    ) {
        let (workspace_id, instance) = (&workspace.id, &workspace.instance_id);
        if let Some(link) = worker.take_link() {
            self.stop_link(&link, deadline).await;
        }
        worker.disconnect();
        let start = worker.start();
        // A start under way finds the hub stopping. Its worker may be on the instance until it has let go of the gate.
        let gate = self.worker_gate(workspace_id);
        let mut turn = pin!(gate.lock());
        let turn = if let Ok(cleared) = timeout_at(deadline, &mut turn).await {
            Ok(cleared)
        } else {
            warn!(name: "workspace_worker.still_starting", %workspace_id, "A Worker 7 was still starting as the hub stopped");
            start.give_up();
            timeout(LETS_GO_WITHIN, turn).await
        };
        let Ok(mut cleared) = turn else {
            return warn!(name: "workspace_worker.instance_busy", %workspace_id, "Something else had a Worker 7's instance as the hub stopped");
        };
        match self.provider(&workspace.provider) {
            // Its program goes on with what a dropped start had asked it, which ending the worker could cross.
            Ok(provider) if start.unanswered() && provider.workers_reach() == WorkerReach::Relayed => {
                warn!(name: "workspace_worker.left_starting", %workspace_id, "Left a Worker 7 that its provider may still be starting");
            }
            Ok(provider) => *cleared = self.clear_instance(provider.as_ref(), instance).await,
            Err(e) => {
                warn!(name: "workspace_worker.unended", %workspace_id, error = e.message, "Couldn't end a Worker 7");
            }
        }
    }
}
