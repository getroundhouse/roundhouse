use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use protocol::client::projects::{Change, Edit, ProjectList, Rename};
use protocol::client::records::ProjectRename;
use protocol::client::{ApiError, ClientRequest, ErrorCode, HubNotice};
use protocol::model::{ClientDevice, DeviceId, Project, RpcId};
use tokio::sync::watch;

use super::{Hub, off_thread};
use crate::retries::digest;
use crate::store::operations::Operation;
use crate::store::{RenameKey, Renaming, SavedRename, Store};

#[derive(Clone)]
pub(crate) struct ProjectAccess {
    pub key: DeviceId,
    pub revoked: watch::Receiver<bool>,
}

impl ProjectAccess {
    pub(crate) fn authorize(&self) -> Result<(), ApiError> {
        if *self.revoked.borrow() {
            return Err(ApiError::new(ErrorCode::Unauthorized, "This device no longer has access."));
        }
        Ok(())
    }

    /// The operation key has one owner. Even over loopback the device in the hello is only a label.
    pub(crate) fn rename_key(
        &self,
        key: &[u8],
        issued_ms: Option<u64>,
        said: Option<&ClientDevice>,
        request: &Rename,
    ) -> Result<RenameKey, ApiError> {
        self.authorize()?;
        if key.is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidRequest, "A rename needs an operation ID."));
        }
        let authenticated = Operation::new(
            digest(&(&self.key, "project_rename", key))?,
            digest(&(issued_ms, &request.project, &request.name))?,
        );
        // Goes at client protocol 8 once the last JSON receipts expire. A rollback must find
        // the same ID-only receipt by the former caller label, even when a CLI sent no label.
        let mut historical = Vec::new();
        if let Ok(text) = std::str::from_utf8(key) {
            let input = digest(&ClientRequest::ProjectRename(ProjectRename {
                id: request.project.clone(),
                name: request.name.clone(),
            }))?;
            let caller = said.map(|device| device.id.as_str());
            let legacy = |caller: Option<&str>| {
                digest(&(caller, "project_rename", None::<&str>, text)).map(|id| Operation::new(id, input))
            };
            if issued_ms.is_none() {
                return Ok(RenameKey { operation: legacy(caller)?, historical: vec![authenticated] });
            }
            historical.push(legacy(None)?);
            historical.push(legacy(Some(self.key.as_str()))?);
            if caller.is_some() && caller != Some(self.key.as_str()) {
                historical.push(legacy(caller)?);
            }
        }
        let issued = issued_ms.ok_or_else(|| ApiError::new(ErrorCode::InvalidRequest, "Invalid operation ID."))?;
        Ok(RenameKey { operation: authenticated.issued(issued), historical })
    }
}

impl Hub {
    pub(crate) async fn apply_rename(
        self: &Arc<Self>,
        access: ProjectAccess,
        request: Rename,
        key: Option<RenameKey>,
    ) -> Result<Renaming, ApiError> {
        let hub = self.clone();
        off_thread(move || hub.rename_on_writer(&access, &request, key.as_ref(), None)).await
    }

    /// The blocking task owns both publications even if the caller disappears during commit.
    pub(crate) fn rename_on_writer(
        &self,
        access: &ProjectAccess,
        request: &Rename,
        key: Option<&RenameKey>,
        deadline: Option<Instant>,
    ) -> Result<Renaming, ApiError> {
        let result = self.store.rename_project(request, key, deadline, || access.authorize())?;
        if let Renaming::Applied(project) = &result {
            self.notify(HubNotice::Project(project.as_ref().clone()));
        }
        access.authorize()?;
        Ok(result)
    }

    /// Goes at client protocol 8 if 7 requires the Projects service. JSON replies carry a whole
    /// current record, including on a retry. An ID alone cannot establish the original revision.
    pub(crate) async fn rename_for_record(
        self: &Arc<Self>,
        access: &ProjectAccess,
        said: Option<&ClientDevice>,
        id: Option<&RpcId>,
        asked: ProjectRename,
    ) -> Result<Project, ApiError> {
        let request = Rename { project: asked.id.clone(), name: asked.name };
        let key = id.map(|id| access.rename_key(id.as_str().as_bytes(), None, said, &request)).transpose()?;
        match self.apply_rename(access.clone(), request, key).await? {
            Renaming::TimedOut => Err(ApiError::new(ErrorCode::Unavailable, "The rename timed out.")),
            Renaming::Applied(project) => Ok(*project),
            Renaming::Historical | Renaming::Recorded(SavedRename::Renamed { .. }) => {
                let current = self.blocking(move |store| store.get_project(&asked.id)).await?;
                access.authorize()?;
                Ok(current)
            }
            Renaming::Recorded(SavedRename::ProjectMissing) => {
                Err(ApiError::new(ErrorCode::NotFound, format!("no project {}", asked.id)))
            }
            Renaming::Recorded(SavedRename::EmptyName | SavedRename::ControlCharacter) => {
                Err(ApiError::new(ErrorCode::InvalidRequest, "Give the project a name."))
            }
        }
    }

    pub(crate) fn project_changes(&self) -> watch::Receiver<()> {
        self.store.project_changes()
    }

    pub(crate) async fn project_summaries(&self, access: &ProjectAccess) -> Result<ProjectList, ApiError> {
        access.authorize()?;
        let list = self.blocking(Store::project_summaries).await?;
        access.authorize()?;
        Ok(list)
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
