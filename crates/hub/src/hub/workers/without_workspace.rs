use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode, error_chain};
use protocol::model::InstanceId;
use providers::Provider;
use tokio::time::Instant;
use tracing::{Instrument as _, warn};

use crate::error::provider_failed;
use crate::hub::Hub;
use crate::incoming::Endpoint;
use crate::worker_link::{Serves, Settings, WorkerLink};

impl Hub {
    /// Starts a worker on an instance its caller made and destroys. On failure nothing is left running.
    pub(in crate::hub) async fn open_worker_on(
        self: &Arc<Self>,
        instance_id: &InstanceId,
        provider: &dyn Provider,
        serves: Serves,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        let span = serves.span(instance_id);
        let (link, settings) = match self.start_worker_on(instance_id, provider, serves).await {
            Ok(opened) => opened,
            Err(failed) => {
                self.retire_worker_v8(instance_id);
                if let Err(e) = provider.kill_worker(instance_id).await {
                    warn!(name: "worker.failed_start_ended", %instance_id, error = error_chain(&e), "Couldn't end a worker that failed to start");
                }
                return Err(failed);
            }
        };
        let link = Arc::new(link);
        let following = link.clone();
        let follow = async move {
            tokio::select! {
                _ = following.closed() => {}
                failed = settings.follow(following.clone()) => {
                    warn!(name: "worker.set_failed", link = %following, error = failed.message, "Let go of a worker that failed what the hub set on it");
                    following.close();
                }
            }
        };
        tokio::spawn(follow.instrument(span));
        Ok(link)
    }

    async fn start_worker_on(
        self: &Arc<Self>,
        instance_id: &InstanceId,
        provider: &dyn Provider,
        serves: Serves,
    ) -> Result<(WorkerLink, Settings), ApiError> {
        let endpoint = Endpoint::dialed_by(provider.workers_reach());
        self.tidy_worker_log(instance_id);
        self.worker_v8.starting(instance_id)?;
        let ticket = self.incoming.worker_ticket(instance_id, endpoint).await?;
        provider.start(instance_id, &self.worker_builds(), &ticket).await.map_err(|e| provider_failed(&e))?;
        let within = provider.starts_or_stops_within();
        let link = self.take_worker_v8(instance_id, within).await.ok_or_else(|| {
            ApiError::new(ErrorCode::Worker, format!("the worker didn't dial the hub within {within:?}"))
        })?;
        let settings = self.set_up_link(&link, provider, serves, false).await?;
        Ok((link, settings))
    }

    /// Returns once nothing of it is left on the instance, which can then be copied, or its provider couldn't end it.
    pub(in crate::hub) async fn stop_worker_on(&self, link: &WorkerLink, provider: &dyn Provider) {
        self.stop_link(link, Instant::now() + self.timers.shutdown_grace).await;
        self.retire_worker_v8(link.instance());
        self.clear_instance(provider, link.instance()).await;
    }
}
