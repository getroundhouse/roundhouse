//! A local worker for Git while adding a project, including the first project on an empty hub.

use std::sync::Arc;

use protocol::client::ApiError;
use protocol::model::{InstanceId, ProviderName};
use providers::Provider;
use tracing::warn;

use super::{Hub, new_id};
use crate::error::provider_failed;
use crate::worker_link::{Opening, STOP_GRACE, Serves, WorkerLink};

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
        let link = self.open_project_worker(&id, Arc::clone(&provider)).await;
        let result = match link {
            Ok(link) => {
                let result = run(Arc::clone(&link)).await;
                link.stop(STOP_GRACE).await;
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
        provider: Arc<dyn Provider>,
    ) -> Result<Arc<WorkerLink>, ApiError> {
        provider.create(id, None, None).await.map_err(|e| provider_failed(&e))?;
        let log = self.worker_log(id);
        WorkerLink::open(Arc::clone(self), provider, Serves::ProjectGit, id.clone(), log.as_deref(), Opening::Started)
            .await
    }
}
