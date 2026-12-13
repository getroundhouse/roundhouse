use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::ExitReason;
use protocol::model::{InstanceId, Seq, SessionId, WorkspaceId, WorkspaceStatus};
use tracing::{Instrument as _, warn};

use super::super::Hub;
use super::super::observations::Keeper;
use super::LeftAtWork;
use super::disconnected_workspaces::Cause;
use super::recovery::{Carried, interrupt};
use crate::spans;
use crate::store::Judged;
use crate::worker_link::WorkerLink;

pub(in super::super) fn not_connected() -> ApiError {
    ApiError::new(
        ErrorCode::Unavailable,
        "the workspace's worker isn't connected to the hub, and is waited for rather than replaced",
    )
}

impl Hub {
    /// Nothing here ends the worker because it's quiet, so it isn't replaced meanwhile. Each look waits
    /// `before_serving` for the dial, which only paces how often the hub's stopping is noticed. A worker that dials and
    /// drops again as it's taken up is waited for again.
    pub(super) async fn wait_for_worker(self: Arc<Self>, workspace_id: WorkspaceId) {
        // A stopping hub needs the disconnected entry to end the worker through its provider.
        while !self.shutting_down.load(Ordering::SeqCst) {
            let read = self.blocking(LeftAtWork::read).await;
            let id = workspace_id.clone();
            let Ok(LeftAtWork { mut sessions, workspaces, untaken }) = read else {
                warn!(name: "recovery.unread", %workspace_id, "Couldn't read what is left at work to wait for a worker");
                self.disconnected.clear(&workspace_id);
                return;
            };
            let being_moved = workspaces.iter().any(|workspace| {
                workspace.id == id
                    && matches!(workspace.status, WorkspaceStatus::Archiving | WorkspaceStatus::Restoring)
            });
            let at_work = sessions.remove(&id).unwrap_or_default();
            let untaken = Arc::new(Mutex::new(untaken));
            self.disconnected.begin_attempt(&id);
            if let Carried::Done(told) = self.carry_on_workspace(&id, at_work, being_moved, untaken).await {
                // The hub serves, so nothing else sends it.
                self.after_judging(told).await;
                if self.disconnected.clear_unless_dropped_again(&id) {
                    return;
                }
            }
        }
    }

    /// Marks the workspace disconnected before anything else sees the connection ended, and returns whether it newly
    /// is, or `None` if the link has been replaced or the hub is shutting down. One that was disconnected already, as
    /// its worker was being taken up, is told that it dropped again, so waiting for it doesn't end.
    pub(crate) fn begin_disconnect(
        &self,
        workspace_id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        instance_id: &InstanceId,
    ) -> Option<bool> {
        let workers = self.workers.lock();
        if !link.is_current(&workers, workspace_id) || self.shutting_down.load(Ordering::SeqCst) {
            return None;
        }
        // Before it leaves the map, so a worker wanted meanwhile isn't started on the instance.
        let newly = self.disconnected.mark(workspace_id, instance_id, Cause::ConnectionDropped, false, Some(link.id));
        if !newly {
            self.disconnected.dropped_again(workspace_id, link.id);
        }
        self.disconnected.worker_reports(workspace_id, link.reports_what_it_holds());
        Some(newly)
    }

    /// The worker may be running yet, with its agents, so it isn't ended, and its sessions aren't told their agents
    /// are lost. Boxed, since waiting opens a link, whose reading may end in a worker disconnected again.
    pub(crate) fn worker_disconnected<'a>(
        self: &'a Arc<Self>,
        workspace_id: &'a WorkspaceId,
        link: &'a Arc<WorkerLink>,
        instance_id: &'a InstanceId,
        newly: bool,
    ) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'a>> {
        Box::pin(self.disconnecting(workspace_id, link, instance_id, newly))
    }

    async fn disconnecting(
        self: &Arc<Self>,
        workspace_id: &WorkspaceId,
        link: &Arc<WorkerLink>,
        instance_id: &InstanceId,
        newly: bool,
    ) {
        // The connection may still be open, as when the worker dialed again before the hub's own timer ran out.
        link.kill();
        // Under the gate, so a worker taken up meanwhile, which holds it as it's opened, isn't taken for this one.
        let gate = self.worker_gate(workspace_id);
        let mut cleared = gate.lock().await;
        let removed = {
            let mut workers = self.workers.lock();
            let current = link.is_current(&workers, workspace_id);
            if current {
                workers.remove(workspace_id);
            }
            current
        };
        if removed {
            // What's on the instance is no longer known to be what the hub holds, so whatever clears it next, as for a
            // worker found gone, ends the worker and its agents.
            *cleared = false;
        }
        drop(cleared);
        warn!(
            name: "worker.disconnected",
            %workspace_id,
            %instance_id,
            "A worker's connection ended with no goodbye, so its workspace is disconnected until it dials again"
        );
        self.terminals_lost(link.id).await;
        self.changes_watcher_gone(workspace_id, link).await;
        self.keeper_went(Keeper::Worker(link.id)).await;
        if newly {
            let span = spans::workspace(workspace_id);
            tokio::spawn(self.clone().wait_for_worker(workspace_id.clone()).instrument(span));
        }
    }

    /// Starting a worker would end the disconnected one, which may be at work. First waits for its provider to say
    /// whether it's gone, within what a starting hub gives one, so a request doesn't fail only because it wasn't asked.
    pub(in super::super) async fn refuse_while_disconnected(&self, workspace_id: &WorkspaceId) -> Result<(), ApiError> {
        if !self.disconnected.contains(workspace_id) {
            return Ok(());
        }
        let _ = tokio::time::timeout(self.timers.before_serving, self.disconnected.until_settled(workspace_id)).await;
        if self.disconnected.contains(workspace_id) { Err(not_connected()) } else { Ok(()) }
    }

    pub(crate) fn is_disconnected(&self, workspace_id: &WorkspaceId) -> bool {
        self.disconnected.contains(workspace_id)
    }

    pub(crate) async fn wait_until_connected(&self, workspace_id: &WorkspaceId) {
        self.disconnected.until_connected(workspace_id).await;
    }

    /// Returns which sessions recorded it, so none is interrupted a second time.
    pub(in super::super) async fn tell_agents_lost(&self, workspace_id: &WorkspaceId) -> HashSet<SessionId> {
        let links = self.disconnected.dropped_links(workspace_id);
        let sessions: Vec<_> = self
            .sessions
            .lock()
            .live
            .values()
            .filter(|session| session.workspace_id == *workspace_id)
            .cloned()
            .collect();
        let mut told = HashSet::new();
        for session in sessions {
            for link in &links {
                if session.agent_lost(*link, ExitReason::WorkerLost).await {
                    told.insert(session.id.clone());
                }
            }
        }
        told
    }

    /// Interrupts the session through the store as the hub starts, when no session is live, and through the session
    /// once a client following it has made it live. Returns what interrupting it through the store told, as the follow
    /// of a start tells of its prompt dropped, for the caller to send. The session tells what it records itself.
    pub(super) async fn interrupt_session(&self, id: SessionId, untaken: Vec<Seq>) -> Judged {
        let live = self.sessions.lock().live.get(&id).cloned();
        let Some(live) = live else {
            return self.write(move |store| interrupt(store, &id, untaken)).await;
        };
        let waiting = {
            let id = id.clone();
            self.blocking(move |store| Ok(store.sessions_following_by_task()?.contains(&id))).await.unwrap_or(false)
        };
        // A worker that was connected to this hub went with its agents, as one found gone does, where one an earlier
        // hub left is only what that hub's restart cut off.
        let reason =
            if self.disconnected.dropped(&live.workspace_id) { ExitReason::WorkerLost } else { ExitReason::HubRestart };
        live.interrupted_with_no_agent(waiting, reason).await;
        Judged::default()
    }

    /// Ends the workers still disconnected as the hub stops for good, since nothing carries on with them. The hub has
    /// no connection to them, so their providers end them.
    pub(in super::super) async fn end_disconnected_workers(&self) {
        let waiting = self.disconnected.ids();
        for workspace_id in waiting {
            let provider = self.workspace(&workspace_id).await.and_then(|workspace| {
                self.provider(&workspace.provider).map(|provider| (provider, workspace.instance_id))
            });
            match provider {
                Ok((provider, instance_id)) => {
                    self.clear_instance(provider.as_ref(), &instance_id).await;
                }
                Err(e) => {
                    warn!(
                        name: "worker.disconnected_unended",
                        %workspace_id,
                        error = e.message,
                        "Couldn't end a worker the hub never reached"
                    );
                }
            }
        }
    }
}
