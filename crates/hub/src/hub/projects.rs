use std::time::Instant;

use protocol::client::projects::Rename;
use protocol::client::{ApiError, HubNotice};
use tokio::sync::watch;

use super::Hub;
use crate::incoming::ClientAccess;
use crate::store::Renaming;

impl Hub {
    #[cfg(test)]
    pub(crate) async fn apply_rename(
        self: &std::sync::Arc<Self>,
        access: ClientAccess,
        request: Rename,
    ) -> Result<Renaming, ApiError> {
        let hub = self.clone();
        super::off_thread(move || hub.rename_on_writer(&access, &request, None)).await
    }

    /// The blocking task owns both publications even if the caller disappears during commit.
    pub(crate) fn rename_on_writer(
        &self,
        access: &ClientAccess,
        request: &Rename,
        deadline: Option<Instant>,
    ) -> Result<Renaming, ApiError> {
        let result = self.store.rename_project(request, deadline, || access.registered_json())?;
        if let Renaming::Applied(project) = &result {
            self.notify(HubNotice::Project(project.as_ref().clone()));
        }
        access.authorize_json()?;
        Ok(result)
    }

    pub(crate) fn project_changes(&self) -> watch::Receiver<()> {
        self.store.project_changes()
    }
}
