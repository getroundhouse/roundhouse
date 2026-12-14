use std::io;
use std::time::Duration;

use async_trait::async_trait;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use protocol::provider::{
    ANSWERED_WITHIN, Create, Destroy, EndWorker, KillWorker, List, MakeBaseImage, Start, WorkerLiveness, WorkerState,
};
use providers::{Capabilities, Instance, Provider, ProviderError, Size, WorkerBuilds, WorkerEnvironment};

use super::ProgramProvider;

#[async_trait]
impl Provider for ProgramProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn capabilities(&self) -> Capabilities {
        self.state.borrow().declared.as_ref().map_or_default(|d| d.capabilities.clone())
    }

    async fn environment(&self) -> Result<WorkerEnvironment, ProviderError> {
        self.say_hello().await?;
        self.state.borrow().declared.as_ref().map(|d| d.environment).ok_or_else(|| {
            ProviderError::io("reading a provider's environment", io::Error::other("missing provider declaration"))
        })
    }

    fn starts_or_stops_within(&self) -> Duration {
        // Each request to the provider has as long, which is meant for a cloud's VM starting, since a provider doesn't
        // say how long it takes. A start, up to its worker running, is two of them, a start and a connect.
        ANSWERED_WITHIN.saturating_mul(2)
    }

    async fn create(
        &self,
        instance_id: &InstanceId,
        from: Option<&InstanceId>,
        size: Option<Size>,
    ) -> Result<(), ProviderError> {
        self.call(Create { instance_id: instance_id.clone(), from: from.cloned(), size }).await
    }

    async fn start(
        &self,
        instance_id: &InstanceId,
        workers: &WorkerBuilds,
        ticket: Option<&WorkerTicket>,
    ) -> Result<(), ProviderError> {
        // The hub gives every remote provider's start a ticket, and only the local provider's goes without.
        let ticket = ticket.cloned().ok_or(ProviderError::Unsupported("start a worker without a ticket"))?;
        // Its targets come with its hello, which a start can be the first to need.
        self.say_hello().await?;
        let targets = self.capabilities().targets;
        let published = self.published.for_targets(&targets, &workers.files).await.map_err(|e| {
            ProviderError::io(format!("finding the worker for provider {}'s machines", self.name), io::Error::other(e))
        })?;
        let workers = WorkerBuilds { files: workers.files.clone(), published };
        self.call(Start { instance_id: instance_id.clone(), workers, ticket }).await
    }

    async fn end_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(EndWorker { instance_id: instance_id.clone() }).await
    }

    async fn kill_worker(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(KillWorker { instance_id: instance_id.clone() }).await
    }

    async fn destroy(&self, instance_id: &InstanceId) -> Result<(), ProviderError> {
        self.call(Destroy { instance_id: instance_id.clone() }).await
    }

    async fn list(&self) -> Result<Vec<Instance>, ProviderError> {
        Ok(self.call(List).await?.instances)
    }

    async fn open_preflight(
        &self,
        launch: &providers::OpenPreflight,
    ) -> Result<protocol::provider::Command, ProviderError> {
        self.call(launch.clone()).await
    }

    async fn worker_state(&self, instance_id: &InstanceId) -> Result<WorkerLiveness, ProviderError> {
        Ok(self.call(WorkerState { instance_id: instance_id.clone() }).await?.state)
    }

    async fn make_base_image(&self, instance_id: &InstanceId) -> Result<Option<u64>, ProviderError> {
        let made = self.call(MakeBaseImage { instance_id: instance_id.clone(), report_storage: true }).await?;
        Ok(made.allocated_bytes)
    }
}
