use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use tokio::sync::oneshot;
use tokio::task::JoinSet;
use tracing::warn;

use super::Hub;
use crate::session::Item;
use crate::store::Store;
use crate::worker_link::WorkerLink;

impl Hub {
    pub(crate) fn request_shutdown(&self) {
        self.shutdown.notify_one();
    }

    /// Asks the hub to stop, even once it was asked to restart, since a stop says nothing carries on with the workers.
    pub(crate) fn request_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.request_shutdown();
    }

    /// Waits for every request except the caller's `own`, which counts until its reply has gone.
    #[expect(
        clippy::disallowed_methods,
        reason = "how often a restart checks for setup scripts, requests and prompts still on their way"
    )]
    pub(crate) fn request_restart(self: &Arc<Self>, own: u32) {
        if self.restarting.swap(true, Ordering::SeqCst) {
            return;
        }
        let hub = self.clone();
        tokio::spawn(async move {
            while !hub.setup_gates.lock().is_empty()
                || hub.requests.load(Ordering::SeqCst) > own
                || !hub.close_prompts_for_restart()
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            hub.request_shutdown();
        });
    }

    /// The client gets its reply as soon as a prompt is recorded. Until the worker has it, a restart could leave
    /// the next hub with no agent to ask whether the prompt arrived.
    fn close_prompts_for_restart(&self) -> bool {
        let Ok(mut closed) = self.prompts_closed.try_write() else { return false };
        // A disconnected worker can stay away indefinitely. The next hub asks what it holds when it dials back.
        if self
            .sessions
            .lock()
            .live
            .values()
            .any(|session| session.has_prompt_to_deliver() && !self.is_disconnected(&session.workspace_id))
        {
            return false;
        }
        *closed = true;
        true
    }

    /// Hold while recording a prompt and again while handing it over. Between the two, the session's list of
    /// prompts waiting for delivery keeps the hub from restarting.
    pub(crate) async fn prompt_guard(&self) -> Result<tokio::sync::RwLockReadGuard<'_, bool>, ApiError> {
        let closed = self.prompts_closed.read().await;
        if *closed { Err(shutting_down()) } else { Ok(closed) }
    }

    pub(crate) fn restarting(&self) -> bool {
        self.restarting.load(Ordering::SeqCst) && !self.stopping.load(Ordering::SeqCst)
    }

    /// What the client sent before this either still counts as a request or has left its mark, such as an agent at
    /// work, since a prompt's agent is at work from when the prompt is recorded.
    pub(crate) fn shutdown_if_idle(&self) -> Result<(), ApiError> {
        let mut status = self.status();
        // Counted as it's read, so the stop request itself doesn't keep the hub from stopping.
        status.requests = status.requests.saturating_sub(1);
        // A workspace whose worker can't be reached is at work, since the agents it runs may be, and stopping ends it.
        if !status.is_idle() || self.disconnected.any() {
            return Err(ApiError::new(ErrorCode::Conflict, "the hub is busy, so it wasn't stopped"));
        }
        self.request_stop();
        Ok(())
    }

    /// Ends what the hub does by itself and stops its workers, with their agents, in the order a hub that runs does as
    /// it stops. For a hub nothing runs, such as one in memory, whose process doesn't end with it.
    pub async fn stop(self: &Arc<Self>) {
        self.stop_jobs();
        self.stop_preflight_workers().await;
        self.browser.stop().await;
        tokio::join!(self.stop_renewing_plans(), self.stop_renewing_tool_sign_ins());
        self.stop_all_workers().await;
        self.shut_down_providers().await;
        // Once what their workers sent is recorded, which stopping them waits for.
        let sessions: Vec<_> = self.sessions.lock().live.drain().map(|(_, session)| session).collect();
        for session in sessions {
            session.end().await;
        }
    }

    pub(crate) async fn stop_all_workers(self: &Arc<Self>) {
        // Refuse new workers first, so a client still connected can't start one behind this, and refuse any that dials.
        self.shutting_down.store(true, Ordering::SeqCst);
        self.incoming.refuse_more();
        self.worker_v7.disconnect();
        // Before their agents go, so the exit of one whose only work is a wait the next hub keeps cuts nothing off.
        let waiting = self.blocking(Store::sessions_following_by_task).await.unwrap_or_default();
        let sessions: Vec<_> =
            self.sessions.lock().live.values().filter(|session| waiting.contains(&session.id)).cloned().collect();
        for session in sessions {
            session.outlive_this_hub().await;
        }
        let links: Vec<_> = self.workers.lock().iter().map(|(id, link)| (id.clone(), link.clone())).collect();
        for (_, link) in &links {
            link.close().await;
        }
        // One deadline for all of them, so several stuck workers don't add up.
        let deadline = tokio::time::Instant::now() + self.timers.shutdown_grace;
        let mut stuck = JoinSet::new();
        for (workspace_id, link) in links {
            if tokio::time::timeout_at(deadline, link.wait_closed()).await.is_err() {
                warn!(name: "worker.not_stopped", %workspace_id, "A worker didn't stop in time");
                // The hub's exit would end the worker, but not its agents, which would run on unwatched.
                let hub = self.clone();
                stuck.spawn(async move { hub.end_stuck_worker_of(&workspace_id, &link).await });
            }
        }
        stuck.join_all().await;
        self.end_disconnected_workers().await;
        // So the next hub doesn't wait for them to dial it.
        if let Err(e) = self.blocking(Store::forget_dialing_workers).await {
            warn!(name: "dialed.unforgotten", error = e.message, "Couldn't forget the workers that dialed the hub");
        }
        self.flush_sessions().await;
    }

    /// One opened as the hub began to stop, after it took the workers it stops or leaves, goes as they do.
    pub(super) async fn let_go_of_one_too_late(self: &Arc<Self>, link: &Arc<WorkerLink>) {
        if self.restarting() {
            link.leave(self, tokio::time::Instant::now() + self.timers.shutdown_grace).await;
        } else {
            link.close().await;
        }
    }

    /// Waits until each has let this hub go, so the next hub, which may start at once, isn't refused as a second hub.
    pub(crate) async fn leave_workers(self: &Arc<Self>) {
        self.shutting_down.store(true, Ordering::SeqCst);
        // Before any is left, so one that dials again at once dials the next hub, not this one.
        self.incoming.refuse_more();
        self.worker_v7.disconnect();
        let links: Vec<_> = self.workers.lock().values().cloned().collect();
        // One deadline for all of it, so several stuck workers don't add up.
        let deadline = tokio::time::Instant::now() + self.timers.shutdown_grace;
        for link in &links {
            link.leave(self, deadline).await;
        }
        for link in &links {
            if tokio::time::timeout_at(deadline, link.wait_closed()).await.is_err() {
                warn!(name: "worker.not_let_go", "A worker didn't let this hub go in time");
                break;
            }
        }
        self.flush_sessions().await;
    }

    async fn flush_sessions(&self) {
        let sessions: Vec<_> = self.sessions.lock().live.values().cloned().collect();
        for session in sessions {
            let (done, flushed) = oneshot::channel();
            session.send_item(Item::Flush(done)).await;
            let _ = flushed.await;
        }
    }
}

pub(super) fn shutting_down() -> ApiError {
    ApiError::new(ErrorCode::Conflict, "the hub is shutting down")
}
