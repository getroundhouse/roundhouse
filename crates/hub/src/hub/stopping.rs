use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use tokio::task::JoinSet;
use tracing::warn;

use super::Hub;
use crate::store::Store;

impl Hub {
    pub(crate) fn request_shutdown(&self) {
        self.shutdown.notify_one();
    }

    /// Asks the hub to stop, even once it was asked to restart, since a stop says nothing carries on with the workers.
    pub(crate) fn request_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.request_shutdown();
    }

    /// Goes once the setup scripts and requests under way are done. A prompt not yet delivered isn't waited for, since
    /// it's saved, and the next hub asks the worker whether it arrived.
    #[expect(
        clippy::disallowed_methods,
        reason = "how often a restart checks for setup scripts and requests under way"
    )]
    pub(crate) fn request_restart(self: &Arc<Self>) {
        if self.restarting.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = self.clone();
        tokio::spawn(async move {
            while hub.requests.load(Ordering::SeqCst) != 0 || hub.setup_holds_a_restart() {
                #[cfg(test)]
                hub.restart_waits.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            hub.request_shutdown();
        });
    }

    /// A worker out of reach can stay away indefinitely, and the next hub follows its setup once it's back.
    fn setup_holds_a_restart(&self) -> bool {
        self.schedulers.setting_up().iter().any(|id| !self.is_disconnected(id))
    }

    pub(crate) fn restarting(&self) -> bool {
        self.restarting.load(Ordering::SeqCst) && !self.stopping.load(Ordering::SeqCst)
    }

    /// Ends what the hub does by itself and stops its workers, with their agents, in the order a hub that runs does as
    /// it stops. For a hub nothing runs, such as one in memory, whose process doesn't end with it.
    pub async fn stop(self: &Arc<Self>) {
        self.drain_client_commands().await;
        self.stop_jobs();
        self.stop_preflight_workers().await;
        self.browser.stop().await;
        tokio::join!(self.stop_renewing_plans(), self.stop_renewing_tool_sign_ins());
        self.stop_all_workers().await;
        self.shut_down_providers().await;
    }

    pub(crate) async fn stop_all_workers(self: &Arc<Self>) {
        // Refuse new workers first, so a client still connected can't start one behind this, and refuse any that dials.
        self.shutting_down.store(true, Ordering::SeqCst);
        self.incoming.refuse_more();
        let workers = self.refuse_workers_v8().await;
        // One deadline for all of them, so several stuck workers don't add up.
        let deadline = tokio::time::Instant::now() + self.timers.shutdown_grace;
        let mut ending = JoinSet::new();
        for (workspace, worker) in workers {
            let hub = self.clone();
            ending.spawn(async move { hub.stop_worker_v8(&workspace, worker, deadline).await });
        }
        ending.join_all().await;
        self.end_disconnected_workers().await;
        // So the next hub doesn't wait for them to dial it.
        if let Err(e) = self.blocking(Store::forget_dialing_workers).await {
            warn!(name: "dialed.unforgotten", error = e.message, "Couldn't forget the workers that dialed the hub");
        }
        self.schedulers.finish().await;
    }

    pub(crate) async fn leave_workers(self: &Arc<Self>) {
        self.shutting_down.store(true, Ordering::SeqCst);
        // Before any is left, so one that dials again at once dials the next hub, not this one.
        self.incoming.refuse_more();
        for worker in self.worker_v8.refuse().into_values() {
            // The next hub has the instance from here on.
            worker.start().give_up();
            worker.disconnect();
        }
        self.schedulers.finish().await;
    }
}

pub(super) fn shutting_down() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "the hub is shutting down")
}
