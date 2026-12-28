//! A local worker for Git while adding a project, including the first project on an empty hub.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{InstanceId, ProviderName};
use providers::Provider;
use tracing::warn;

use super::{Hub, new_id};
use crate::error::provider_failed;
use crate::worker_link::{Serves, WorkerLink};

impl Hub {
    /// The instance stays in Creating so a restart cleans it up even if the hub stops in the middle of a clone.
    /// Keep the task that owns it alive through cleanup when the client goes away.
    pub(super) async fn with_project_worker<T: Send>(
        self: &Arc<Self>,
        run: impl AsyncFnOnce(Arc<WorkerLink>) -> Result<T, ApiError> + Send,
    ) -> Result<T, ApiError> {
        let name = ProviderName::from(ProviderName::LOCAL);
        let provider = self.provider(&name)?;
        let id = InstanceId::from(new_id());
        let instance = id.clone();
        self.blocking(move |store| store.instance_creating(&instance, &name)).await?;
        let link = self.open_project_worker(&id, provider.as_ref()).await;
        let result = match link {
            Ok(link) => {
                let result = run(Arc::clone(&link)).await;
                self.stop_worker_on(&link, provider.as_ref()).await;
                result
            }
            Err(e) => Err(e),
        };
        if let Err(error) = self.destroy_instance(provider.as_ref(), &id).await {
            warn!(
                name: "project.worker_left",
                instance_id = %id,
                error = error.message,
                "Couldn't remove the project worker"
            );
        }
        result
    }

    async fn open_project_worker(
        self: &Arc<Self>,
        id: &InstanceId,
        provider: &dyn Provider,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        provider.create(id, None, None).await.map_err(|e| provider_failed(&e))?;
        self.open_worker_on(id, provider, Serves::ProjectGit).await
    }
}
