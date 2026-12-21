//! Checkout-free ephemeral Worker 7 instances for one-off model discovery.
//!
//! Every instance stays in `Creating` so a hub crash cleans it up on next startup via `settle_providers`, and
//! `cleanup_ephemeral` runs both on completion and in the job supervisor's `after` hook on timeout or cancellation.

use std::sync::Arc;
use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{CliVersion, InstanceId, ProviderName};
use protocol::worker::preflight::{
    ModelDiscovery, ModelDiscoveryOutcome, ModelDiscoveryRequest, ModelDiscoverySubmission,
};
use providers::Provider;
use rrpc::Admission;
use rrpc_jobs::{Job, Phase, Run, StatusWatch};
use tokio::sync::{Mutex as AsyncMutex, oneshot, watch};
use tracing::warn;

use super::super::{Hub, WorkerLinkV7, new_id};
use super::discovery::PreflightAnswer;
use crate::error::provider_failed;
use crate::incoming::Endpoint;
use crate::jobs::step;

const CANCEL_WITHIN: Duration = Duration::from_secs(2);
const SHUTDOWN_WITHIN: Duration = Duration::from_secs(3);
const STOP_ALL_WITHIN: Duration = Duration::from_secs(10);

pub(super) struct ActiveEphemeral {
    provider: Arc<dyn Provider>,
    instance: InstanceId,
    /// Completes when an in-flight `create` or `start` RPC returns so cleanup never sends
    /// `destroy` concurrently with a provider call whose lookup task was aborted mid-flight.
    provider_call: Option<watch::Receiver<bool>>,
    link: Option<Arc<WorkerLinkV7>>,
    job: Option<Run>,
}

pub(super) type EphemeralSlot = Arc<AsyncMutex<Option<ActiveEphemeral>>>;

impl Hub {
    /// Boots a checkout-free ephemeral Worker 7 instance on `provider_name`, passes the connected link to `work`,
    /// and leaves teardown to `cleanup_ephemeral` (which runs on completion, timeout, cancellation, and shutdown).
    pub(super) async fn run_ephemeral_preflight<T, F, Fut>(
        self: &Arc<Self>,
        provider_name: &ProviderName,
        slot: &EphemeralSlot,
        work: F,
    ) -> Result<T, ApiError>
    where
        F: FnOnce(Arc<WorkerLinkV7>, EphemeralSlot) -> Fut,
        Fut: Future<Output = Result<T, ApiError>>,
    {
        let provider = self.provider(provider_name)?;
        let Some(endpoint) = Endpoint::dialed_by(provider.workers_reach()) else {
            return Err(ApiError::new(
                ErrorCode::Unavailable,
                format!("provider {provider_name} cannot run preflight workers"),
            ));
        };
        if self.model_lists.ephemeral.lock().is_none() {
            return Err(ApiError::new(ErrorCode::Unavailable, "the hub is stopping"));
        }
        let id = InstanceId::from(new_id());
        let (instance, name) = (id.clone(), provider_name.clone());
        self.blocking(move |store| store.instance_creating(&instance, &name)).await?;
        let registered = {
            let mut active = self.model_lists.ephemeral.lock();
            if let Some(slots) = active.as_mut()
                && let Ok(mut guard) = slot.try_lock()
            {
                slots.retain(|existing| !existing.try_lock().is_ok_and(|g| g.is_none()));
                *guard = Some(ActiveEphemeral {
                    provider: Arc::clone(&provider),
                    instance: id.clone(),
                    provider_call: None,
                    link: None,
                    job: None,
                });
                slots.push(Arc::clone(slot));
                true
            } else {
                false
            }
        };
        if !registered {
            let owned = id.clone();
            let _ = self.blocking(move |store| store.instance_destroyed(&owned)).await;
            return Err(ApiError::new(ErrorCode::Unavailable, "the hub is stopping"));
        }

        let link = self.boot_ephemeral_worker(&provider, &id, endpoint, slot).await?;
        work(link, Arc::clone(slot)).await
    }

    pub(super) async fn preflight_models_v7(
        self: &Arc<Self>,
        provider_name: &ProviderName,
        request: ModelDiscoveryRequest,
        expected_cli_version: Option<&CliVersion>,
        slot: &EphemeralSlot,
    ) -> Result<PreflightAnswer, ApiError> {
        let expected = expected_cli_version.cloned();
        self.run_ephemeral_preflight(provider_name, slot, move |link, slot| async move {
            run_models_job(link, request, expected.as_ref(), slot).await
        })
        .await
    }

    async fn boot_ephemeral_worker(
        self: &Arc<Self>,
        provider: &Arc<dyn Provider>,
        id: &InstanceId,
        endpoint: Endpoint,
        slot: &EphemeralSlot,
    ) -> Result<Arc<WorkerLinkV7>, ApiError> {
        step("creating a preflight worker instance");
        {
            let (provider, id) = (Arc::clone(provider), id.clone());
            run_provider_call(slot, async move { provider.create(&id, None, None).await }).await?;
        }
        step("starting a preflight worker");
        let ticket = self.incoming.worker_ticket_v7(id, endpoint).await?;
        let workers = self.worker_builds();
        {
            let (provider, id) = (Arc::clone(provider), id.clone());
            run_provider_call(slot, async move { provider.start(&id, &workers, Some(&ticket)).await }).await?;
        }

        step("waiting for the preflight worker to connect");
        let within = provider.starts_or_stops_within();
        let Some(link) = self.take_worker_v7(id, within).await else {
            return Err(ApiError::new(
                ErrorCode::Worker,
                format!("the preflight worker didn't connect within {}s", within.as_secs()),
            ));
        };
        let link = Arc::new(link);
        if let Some(active) = slot.lock().await.as_mut() {
            active.link = Some(Arc::clone(&link));
        }
        Ok(link)
    }

    /// Cancels, shuts down, and destroys any ephemeral preflight instances still running after `stop_jobs` aborted
    /// their lookup tasks. Bounded so a hung provider cannot stall hub shutdown; any instance still unremoved stays in
    /// the store for startup recovery.
    pub(crate) async fn stop_preflight_workers(self: &Arc<Self>) {
        let slots = self.model_lists.ephemeral.lock().take().unwrap_or_default();
        let mut cleaning = tokio::task::JoinSet::new();
        for slot in slots {
            let hub = Arc::clone(self);
            cleaning.spawn(async move { hub.cleanup_ephemeral(&slot).await });
        }
        if tokio::time::timeout(STOP_ALL_WITHIN, cleaning.join_all()).await.is_err() {
            warn!(
                name: "preflight.shutdown_timed_out",
                within_s = STOP_ALL_WITHIN.as_secs(),
                "Timed out destroying ephemeral preflight workers on shutdown; startup recovery will retry"
            );
        }
    }

    pub(super) async fn cleanup_ephemeral(&self, slot: &EphemeralSlot) {
        let mut guard = slot.lock().await;
        let Some(active) = guard.as_mut() else { return };
        if let Some(call) = active.provider_call.as_mut() {
            let _ = tokio::time::timeout(SHUTDOWN_WITHIN, call.wait_for(|done| *done)).await;
            active.provider_call = None;
        }
        if let Some(link) = active.link.take() {
            if let Some(run) = active.job.take() {
                let _ = tokio::time::timeout(CANCEL_WITHIN, link.cancel_job(run)).await;
            }
            let _ = tokio::time::timeout(SHUTDOWN_WITHIN, link.request_shutdown()).await;
            drop(link);
        }
        let instance = active.instance.clone();
        let provider = Arc::clone(&active.provider);
        let destroyed = self.destroy_instance(provider.as_ref(), &instance).await;
        self.retire_worker_v7(&instance);
        if let Err(error) = destroyed {
            warn!(
                name: "preflight.worker_left",
                instance_id = %instance,
                error = error.message,
                "Couldn't destroy an ephemeral preflight worker; startup recovery will retry"
            );
        }
        *guard = None;
    }
}

async fn run_provider_call<F>(slot: &EphemeralSlot, call: F) -> Result<(), ApiError>
where
    F: Future<Output = Result<(), providers::ProviderError>> + Send + 'static,
{
    let (done_tx, done_rx) = watch::channel(false);
    let (result_tx, result_rx) = oneshot::channel();
    {
        let mut guard = slot.lock().await;
        let Some(active) = guard.as_mut() else {
            return Err(ApiError::new(ErrorCode::Unavailable, "the preflight worker was stopped"));
        };
        active.provider_call = Some(done_rx);
        tokio::spawn(async move {
            let result = call.await;
            let _ = result_tx.send(result);
            let _ = done_tx.send(true);
        });
    }
    let result =
        result_rx.await.map_err(|_| ApiError::new(ErrorCode::Worker, "the provider call ended without answering"))?;
    if let Some(active) = slot.lock().await.as_mut() {
        active.provider_call = None;
    }
    result.map_err(|e| provider_failed(&e))
}

async fn run_models_job(
    link: Arc<WorkerLinkV7>,
    request: ModelDiscoveryRequest,
    expected_cli_version: Option<&CliVersion>,
    slot: EphemeralSlot,
) -> Result<PreflightAnswer, ApiError> {
    step("asking the preflight worker which models it offers");
    let job = Job::<ModelDiscovery>::from_id(*uuid::Uuid::new_v4().as_bytes());
    let accepted = match link.start_models(job, request).await {
        Ok(ModelDiscoverySubmission::Started(job) | ModelDiscoverySubmission::Existing(job)) => job,
        Ok(ModelDiscoverySubmission::Unsupported) => {
            return Err(ApiError::new(
                ErrorCode::Unsupported,
                "the worker doesn't support model discovery for that agent",
            ));
        }
        Ok(ModelDiscoverySubmission::Stopping) => {
            return Err(ApiError::new(ErrorCode::Worker, "the preflight worker is stopping"));
        }
        Ok(ModelDiscoverySubmission::IdInUse) => {
            return Err(ApiError::new(ErrorCode::Worker, "the preflight job id was already in use"));
        }
        Err(error) => {
            return Err(ApiError::new(ErrorCode::Worker, format!("couldn't start model discovery: {error}")));
        }
    };
    if let Some(active) = slot.lock().await.as_mut() {
        active.job = Some(accepted.run());
    }
    let watch = match link.watch_models_job(accepted).await {
        Ok(Admission::Accepted(watch)) => watch,
        Ok(Admission::Refused(refusal)) => {
            return Err(ApiError::new(ErrorCode::Worker, format!("couldn't follow model discovery: {refusal:?}")));
        }
        Err(error) => {
            return Err(ApiError::new(ErrorCode::Worker, format!("couldn't follow model discovery: {error}")));
        }
    };
    follow_models_watch(watch, expected_cli_version).await
}

fn check_cli_version(expected: Option<&CliVersion>, actual: Option<&CliVersion>) -> Result<(), ApiError> {
    if let (Some(expected), Some(actual)) = (expected, actual)
        && actual != expected
    {
        return Err(ApiError::new(
            ErrorCode::Unavailable,
            format!("preflight ran CLI version {actual} instead of expected {expected}"),
        ));
    }
    Ok(())
}

async fn follow_models_watch(
    mut watch: StatusWatch<ModelDiscovery>,
    expected_cli_version: Option<&CliVersion>,
) -> Result<PreflightAnswer, ApiError> {
    let mut phase = watch.initial.phase.clone();
    while phase.active() {
        let status = watch.next().await.map_err(|error| {
            ApiError::new(ErrorCode::Worker, format!("lost contact with preflight worker: {error}"))
        })?;
        phase = status.phase;
    }
    match phase {
        Phase::Finished(ModelDiscoveryOutcome::Found { catalog, cli_version, account }) => {
            check_cli_version(expected_cli_version, cli_version.as_ref())?;
            Ok(PreflightAnswer::Found { catalog, account })
        }
        Phase::Finished(ModelDiscoveryOutcome::NotLoggedIn { cli_version }) => {
            check_cli_version(expected_cli_version, cli_version.as_ref())?;
            Ok(PreflightAnswer::NotLoggedIn)
        }
        Phase::Finished(ModelDiscoveryOutcome::Failed { message }) => {
            Err(ApiError::new(ErrorCode::Unavailable, message))
        }
        Phase::Cancelled => Err(ApiError::new(ErrorCode::Unavailable, "model discovery was cancelled")),
        Phase::Lost => Err(ApiError::new(ErrorCode::Worker, "the preflight worker stopped before finishing")),
        Phase::Accepted | Phase::Running(_) | Phase::Cancelling => {
            Err(ApiError::new(ErrorCode::Worker, "preflight job ended in an active phase"))
        }
    }
}
