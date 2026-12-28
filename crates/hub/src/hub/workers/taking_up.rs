use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::ApiError;
use protocol::model::Workspace;
use protocol::worker::connection::WorkerClient;
use providers::Provider;
use tracing::{Instrument as _, info, warn};

use crate::hub::Hub;
use crate::hub::observations::Keeper;
use crate::spans;
use crate::worker_link::{Serves, Settings, WorkerLink, failed};

impl Hub {
    /// Has the workspace use a worker's new connection. On an error the connection closes, and the worker, if it's
    /// running yet, dials again.
    pub(in crate::hub) async fn take_up(
        self: &Arc<Self>,
        workspace: &Workspace,
        link: WorkerLink,
        left_running: bool,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        let provider = self.provider(&workspace.provider)?;
        let id = &workspace.id;
        let serves = Serves::Workspace { id: id.clone(), project: workspace.project_id.clone() };
        let settings = self.set_up_link(&link, provider.as_ref(), serves, left_running).await?;
        let link = self.worker_v7.hold(link)?;
        // After it's held, so a connection that's just ended isn't taken for this one.
        self.disconnected.clear(id);
        let span = spans::worker(id, &workspace.instance_id);
        tokio::spawn(self.clone().attend(workspace.clone(), link.clone(), settings).instrument(span.clone()));
        self.chats_taken_up(workspace, &link);
        let terminals = self.terminals_taken_up(id, &link).await;
        self.worktree_taken_up(id, &link);
        tokio::spawn(self.clone().read_repo_urls(id.clone(), link.clone()).instrument(span));
        if link.is_another_build(self.build) || !self.worker_v7.started_here(&workspace.instance_id) {
            self.stop_once_idle(workspace.clone(), link.clone()).await;
        }
        info!(name: "worker.taken_up", workspace_id = %id, link = %link, left_running, terminals, "Connected to a workspace's worker");
        Ok(link)
    }

    /// Before anything else is asked of the worker.
    pub(super) async fn set_up_link(
        &self,
        link: &WorkerLink,
        provider: &dyn Provider,
        serves: Serves,
        left_running: bool,
    ) -> Result<Settings, ApiError> {
        let build = link.service::<WorkerClient>()?.build().await.map_err(failed)?;
        let mut settings = Settings::of(self, provider, &serves, left_running).await?;
        link.state().identify(serves, build);
        settings.apply(link).await?;
        Ok(settings)
    }

    /// Keeps the worker's settings current until its connection ends, and then waits for it to dial again. Boxed, since
    /// that takes up its next connection, which is attended to in turn.
    fn attend(
        self: Arc<Self>,
        workspace: Workspace,
        link: Arc<WorkerLink>,
        settings: Settings,
    ) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async move {
            let failed = tokio::select! {
                biased;
                _ = link.closed() => None,
                failed = settings.follow(link.clone()) => Some(failed),
            };
            if let Some(failed) = failed
                && link.is_open()
            {
                warn!(name: "worker.set_failed", link = %link, error = failed.message, "Ending a worker that failed what the hub set on it");
                self.end_failed_worker(&workspace, &link).await;
            }
            link.closed().await;
            self.worker_v7.let_go(&link);
            let instance = &workspace.instance_id;
            let expected = self.shutting_down.load(Ordering::SeqCst) || link.state().ending();
            let disconnected = !expected
                && self.disconnected.mark_unless(&workspace.id, instance, || self.worker_v7.held(instance).is_some());
            self.keeper_went(Keeper::Worker(link.id())).await;
            if disconnected {
                warn!(name: "worker.disconnected", link = %link, "A worker's connection ended, so its workspace is disconnected until it dials again");
                self.wait_for_worker(workspace).await;
            }
        })
    }
}
