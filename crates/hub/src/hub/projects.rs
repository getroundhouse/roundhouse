use std::collections::BTreeMap;
use std::time::Instant;

use protocol::client::projects::{Change, Edit, ProjectList, Rename};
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
        let result = self.store.rename_project(request, deadline, || access.authorize_registered())?;
        if let Renaming::Applied(project) = &result {
            self.notify(HubNotice::Project(project.as_ref().clone()));
        }
        access.authorize()?;
        Ok(result)
    }

    pub(crate) fn project_changes(&self) -> watch::Receiver<()> {
        self.store.project_changes()
    }
}

/// Reconcile whole lists. A project's revision also advances for settings and builds, which a
/// name-only reader never needs. A round trip to the same name can advance just the watermark.
pub(crate) fn changes(previous: &ProjectList, current: &ProjectList) -> Option<Change> {
    let mut before: BTreeMap<_, _> = previous.projects.iter().map(|row| (&row.id, &row.name)).collect();
    let mut edits = Vec::new();
    for row in &current.projects {
        if before.remove(&row.id) != Some(&row.name) {
            edits.push(Edit::Replace(row.clone()));
        }
    }
    edits.extend(before.into_keys().cloned().map(Edit::Removed));
    let mut edits = edits.into_iter();
    Some(Change { through: current.through, first: edits.next()?, rest: edits.collect() })
}
