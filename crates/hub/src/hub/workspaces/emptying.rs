//! Asks the worker to take no more work, let go of the files and run the archive script.

use std::sync::Arc;

use protocol::client::{ApiError, ErrorCode};
use protocol::model::WorkspaceId;
use protocol::worker::ArchiveScript;
use protocol::worker::archiving::{ArchiveReached, ArchiveStep, ArchivingClient};
use rrpc::Update;
use tracing::warn;

use super::moving::Proved;
use crate::error::internal;
use crate::hub::Hub;
use crate::lifecycle::{Action, Evidence};
use crate::worker_link::failed;

impl Hub {
    pub(super) async fn close_admission(
        self: &Arc<Self>,
        id: &WorkspaceId,
        action: Action,
    ) -> Result<Proved, ApiError> {
        self.prepare_archive(id, action, ArchiveStep::Close, |_| true).await?;
        Ok(Proved::done(Evidence::AdmissionClosed))
    }

    pub(super) async fn drain(self: &Arc<Self>, id: &WorkspaceId, action: Action) -> Result<Proved, ApiError> {
        let drained = |reached: &ArchiveReached| !matches!(reached, ArchiveReached::Closed);
        match self.prepare_archive(id, action, ArchiveStep::Drain, drained).await? {
            ArchiveReached::DrainFailed(why) => Err(undrained(why)),
            // A script runs only once nothing else uses the files.
            ArchiveReached::Closed
            | ArchiveReached::Drained
            | ArchiveReached::ScriptRunning
            | ArchiveReached::ScriptEnded { .. }
            | ArchiveReached::ScriptUnknown => Ok(Proved::done(Evidence::Drained)),
        }
    }

    /// Asked again after a restart, the worker answers with how the script it ran for this attempt ended.
    pub(super) async fn run_archive_script(
        self: &Arc<Self>,
        id: &WorkspaceId,
        action: Action,
    ) -> Result<Proved, ApiError> {
        let workspace = self.workspace(id).await?;
        let path = workspace.path.clone().ok_or_else(|| internal("a workspace being archived has no path"))?;
        let placement = self.workspace_placement(id).await?;
        let (scripts, env) = self.workspace_scripts(&workspace, &placement).await?;
        let script = (!scripts.archive.is_empty()).then_some(scripts.archive);
        let step = ArchiveStep::Script(Box::new(ArchiveScript { script, source: placement.source, path, env }));
        let ended = |reached: &ArchiveReached| {
            matches!(reached, ArchiveReached::ScriptEnded { .. } | ArchiveReached::ScriptUnknown)
        };
        let why = match self.prepare_archive(id, action, step, ended).await? {
            ArchiveReached::ScriptEnded { code: Some(0), .. } => {
                return Ok(Proved::done(Evidence::ScriptEnded { succeeded: true }));
            }
            ArchiveReached::ScriptEnded { code, error } => error
                .unwrap_or_else(|| format!("the archive script failed with {code:?}. Fix it, or archive with force")),
            ArchiveReached::ScriptUnknown => {
                "nothing says how the archive script ended. Check what it did, then archive with force".to_owned()
            }
            ArchiveReached::DrainFailed(why) => return Err(undrained(why)),
            ArchiveReached::Closed | ArchiveReached::Drained | ArchiveReached::ScriptRunning => {
                return Err(internal("a worker said the archive script had ended before it had"));
            }
        };
        let failed = Evidence::ScriptEnded { succeeded: false };
        if action.confirmed {
            warn!(name: "archive.script_failed", workspace_id = %id, error = why, "The archive script failed");
            return Ok(Proved::done(failed));
        }
        Ok(Proved::refused(failed, ApiError::new(ErrorCode::NeedsForce, why)))
    }

    /// A worker that didn't see an agent exit never will. Its provider ends whatever it left, and another worker is
    /// asked instead.
    async fn prepare_archive(
        self: &Arc<Self>,
        id: &WorkspaceId,
        action: Action,
        step: ArchiveStep,
        enough: impl Fn(&ArchiveReached) -> bool,
    ) -> Result<ArchiveReached, ApiError> {
        let ended = |reached: &ArchiveReached| enough(reached) || matches!(reached, ArchiveReached::DrainFailed(_));
        let reached = self.prepare_on_its_worker(id, action, step.clone(), ended).await?;
        let ArchiveReached::DrainFailed(why) = reached else { return Ok(reached) };
        warn!(name: "archive.worker_replaced", workspace_id = %id, error = why, "Replacing a worker that couldn't stop everything it ran");
        let workspace = self.workspace(id).await?;
        let provider = self.provider(&workspace.provider)?;
        self.close_worker(&workspace, provider.as_ref()).await;
        self.prepare_on_its_worker(id, action, step, ended).await
    }

    /// Asks once on this link, then waits for what the worker says of this attempt.
    async fn prepare_on_its_worker(
        self: &Arc<Self>,
        id: &WorkspaceId,
        action: Action,
        step: ArchiveStep,
        enough: impl Fn(&ArchiveReached) -> bool,
    ) -> Result<ArchiveReached, ApiError> {
        let attempt = action.id.number();
        let link = self.ensure_worker(id).await?;
        let worker: ArchivingClient = link.service()?;
        worker.prepare(attempt, step).await.map_err(failed)?;
        let mut watch = worker.progress().watch().await.map_err(failed)?;
        let mut said = watch.initial.take();
        loop {
            if let Some(progress) = said.take_if(|said| said.attempt == attempt && enough(&said.reached)) {
                return Ok(progress.reached);
            }
            if let Update::Value(next) = watch.next().await.map_err(failed)? {
                said = next;
            }
        }
    }
}

fn undrained(why: String) -> ApiError {
    ApiError::new(ErrorCode::Worker, why)
}
