use std::collections::HashSet;
use std::sync::Arc;

use protocol::client::ApiError;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use providers::Provider;
use tracing::{info, warn};

use super::super::Hub;
use crate::error::provider_failed;
use crate::store::{RecordedInstance, Store};
use crate::worker_dial::Endpoint;

impl Hub {
    /// Run once the hub is serving, so a slow provider can't keep clients waiting. An instance it can't destroy stays
    /// recorded for the next start.
    pub(crate) async fn settle_providers(self: Arc<Self>, unfinished: Vec<RecordedInstance>) {
        self.providers().say_hello().await;
        for instance in unfinished {
            let destroyed = match self.provider(&instance.provider) {
                Ok(provider) => self.destroy_instance(provider.as_ref(), &instance.id).await,
                Err(e) => Err(e),
            };
            match destroyed {
                Ok(()) => {
                    info!(
                        name: "instance.destroyed",
                        instance_id = %instance.id,
                        "Destroyed an instance the last run left part way"
                    );
                }
                Err(e) => {
                    let provider = &instance.provider;
                    warn!(
                        name: "instance.left",
                        instance_id = %instance.id,
                        %provider,
                        error = %e,
                        "An instance the last run left part way is still there"
                    );
                }
            }
        }
    }

    pub(crate) async fn listen_for_workers(&self) {
        let providers = match self.blocking(Store::providers_with_dialing_workers).await {
            Ok(providers) => providers,
            Err(e) => {
                warn!(name: "dialed.unread", error = e.message, "Couldn't read which instances have workers that dial");
                return;
            }
        };
        let endpoints: HashSet<Endpoint> = providers
            .iter()
            .filter_map(|name| self.provider(name).ok())
            .filter_map(|provider| Endpoint::dialed_by(provider.workers_reach()))
            .collect();
        for endpoint in endpoints {
            if let Err(e) = self.dial.ensure_listening(endpoint).await {
                warn!(name: "dialed.unbound", ?endpoint, error = e.message, "Workers can't dial the hub");
            }
        }
    }

    pub(crate) async fn worker_ticket(&self, id: &InstanceId, endpoint: Endpoint) -> Result<WorkerTicket, ApiError> {
        self.dial.ticket(id, endpoint).await
    }

    /// Marked as being destroyed first, so a destroy cut short is finished when the hub next starts.
    pub(crate) async fn destroy_instance(&self, provider: &dyn Provider, id: &InstanceId) -> Result<(), ApiError> {
        let owned = id.clone();
        self.blocking(move |store| store.instance_destroying(&owned)).await?;
        self.finish_destroying_instance(provider, id).await
    }

    /// The store already marked this instance so a restart can complete the same removal.
    pub(crate) async fn finish_destroying_instance(
        &self,
        provider: &dyn Provider,
        id: &InstanceId,
    ) -> Result<(), ApiError> {
        provider.destroy(id).await.map_err(|e| provider_failed(&e))?;
        let owned = id.clone();
        self.blocking(move |store| store.instance_destroyed(&owned)).await
    }
}
