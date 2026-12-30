use std::sync::Arc;
use std::sync::atomic::Ordering;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{Workspace, WorkspaceId};
use providers::Provider;
use tracing::{Instrument as _, info};

use crate::error::{internal, provider_failed};
use crate::hub::carrying_on::not_connected;
use crate::hub::stopping::shutting_down;
use crate::hub::workspace_workers_v8::Start;
use crate::hub::{Hub, WorkerLinkV8};
use crate::incoming::Endpoint;
use crate::store::Store;
use crate::worker_link::dial_unless_gone;

impl Hub {
    /// The workspace's Worker 8, started only where no worker the hub admitted can still be running. `Unavailable`
    /// while one can and isn't connected. Callers at once share one worker.
    pub async fn ensure_worker_v8(self: &Arc<Self>, id: &WorkspaceId) -> Result<Arc<WorkerLinkV8>, ApiError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(shutting_down());
        }
        self.refuse_while_disconnected(id).await?;
        let mut cleared = self.worker_gate(id).lock_owned().await;
        if self.disconnected.contains(id) {
            return Err(not_connected());
        }
        let workspace = self.workspace(id).await?;
        let provider = self.provider(&workspace.provider)?;
        let admitted = self.blocking(Store::instances_with_dialing_workers).await?;
        if admitted.contains(&workspace.instance_id)
            && let Some(link) = self.left_worker_v8(&workspace, provider.as_ref(), &mut cleared).await?
        {
            return Ok(link);
        }
        // Before the instance is touched, so a stop knows of whatever might be touching it.
        let (start, given_up) = self.worker_v8.begin(&workspace.instance_id)?;
        let hub = self.clone();
        // It keeps the gate if its caller goes, as a chat that ends does. A provider's program goes on with what it was
        // asked, which could otherwise end the worker started for the next caller.
        let starting = async move {
            tokio::select! {
                biased;
                Ok(()) = given_up => Err(shutting_down()),
                started = hub.start_worker_v8(&workspace, provider.as_ref(), &start, &mut cleared) => started,
            }
        };
        let started = tokio::spawn(starting.in_current_span()).await;
        started.unwrap_or_else(|e| Err(internal(format!("starting a workspace's Worker 8: {e}"))))
    }

    /// The Worker 8 an earlier hub left on the workspace's instance, or `None` if its provider says it has gone.
    /// `Unavailable` if it hasn't dialed within `before_serving`. Never starts or ends one, so a hub can ask as it
    /// starts.
    pub async fn worker_v8_left_running(
        self: &Arc<Self>,
        id: &WorkspaceId,
    ) -> Result<Option<Arc<WorkerLinkV8>>, ApiError> {
        let gate = self.worker_gate(id);
        let mut cleared = gate.lock().await;
        let workspace = self.workspace(id).await?;
        let provider = self.provider(&workspace.provider)?;
        self.left_worker_v8(&workspace, provider.as_ref(), &mut cleared).await
    }

    async fn left_worker_v8(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        cleared: &mut bool,
    ) -> Result<Option<Arc<WorkerLinkV8>>, ApiError> {
        let (instance, within) = (&workspace.instance_id, self.timers.before_serving);
        if let Some(link) = self.worker_v8.held(instance) {
            return Ok(Some(link));
        }
        self.incoming.ensure_listening(Endpoint::dialed_by(provider.workers_reach())).await?;
        let dialed = self.take_worker_v8(instance, within);
        let Ok(dialed) = dial_unless_gone(self, provider, instance, within, dialed).await else {
            self.worker_gone(workspace, provider, cleared).await;
            return Ok(None);
        };
        let link = self.take_up(workspace, dialed.ok_or_else(not_connected)?, true).await?;
        *cleared = true;
        info!(name: "workspace_worker.connected_again", workspace_id = %workspace.id, "Connected again to a Worker 8");
        Ok(Some(link))
    }

    async fn start_worker_v8(
        self: &Arc<Self>,
        workspace: &Workspace,
        provider: &dyn Provider,
        start: &Start,
        cleared: &mut bool,
    ) -> Result<Arc<WorkerLinkV8>, ApiError> {
        let (instance, endpoint) = (&workspace.instance_id, Endpoint::dialed_by(provider.workers_reach()));
        if !*cleared && !start.answered(self.clear_instance(provider, instance)).await {
            return Err(ApiError::new(ErrorCode::Unavailable, "what was running for the workspace couldn't be ended"));
        }
        self.worker_v8.starting(instance)?;
        // Until it's linked, so a start that panics leaves the next to clear the instance first.
        *cleared = false;
        let started = async {
            let ticket = self.incoming.worker_ticket(instance, endpoint).await?;
            self.tidy_worker_log(instance);
            start
                .answered(provider.start(instance, &self.worker_builds(), &ticket))
                .await
                .map_err(|e| provider_failed(&e))?;
            let within = provider.starts_or_stops_within();
            let link = self.take_worker_v8(instance, within).await.ok_or_else(|| {
                ApiError::new(ErrorCode::Worker, format!("no Worker 8 dialed the hub within {within:?}"))
            })?;
            self.take_up(workspace, link, false).await
        };
        match started.await {
            Ok(link) => {
                *cleared = true;
                info!(name: "workspace_worker.started", workspace_id = %workspace.id, "Started a workspace's Worker 8");
                Ok(link)
            }
            // Refusing dials can wake this start before cancellation reaches it. A restart leaves the worker
            // for the next hub. An explicit stop already owns cleanup.
            Err(_) if self.shutting_down.load(Ordering::SeqCst) => Err(shutting_down()),
            Err(e) => {
                *cleared = start.answered(self.clear_instance(provider, instance)).await;
                Err(e)
            }
        }
    }
}
