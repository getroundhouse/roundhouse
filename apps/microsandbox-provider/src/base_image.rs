//! A base image is a snapshot of a sandbox's disk, kept under the sandbox's name, so the instance the hub had built is
//! the one it names to make another from. Microsandbox copies a snapshot's disk into each sandbox made from it, so an
//! image can be removed while sandboxes made from it run.

use microsandbox::sandbox::SandboxStatus;
use microsandbox::{Checkpoint, Sandbox, Snapshot};
use providers::ProviderError;
use tracing::info;

use crate::guest;
use crate::provider::failed;
use crate::sandbox::{run, status};

/// The snapshot `name`d, found among all there are rather than opened by name, since the library has no one error for
/// a name it has no snapshot under.
pub(crate) async fn kept(name: &str) -> Result<Option<Snapshot>, ProviderError> {
    Ok(all().await?.into_iter().find(|snapshot| snapshot.name() == name))
}

pub(crate) async fn all() -> Result<Vec<Snapshot>, ProviderError> {
    Snapshot::list().await.map_err(|e| failed("listing the base images", &e))
}

/// Keeps the disk of `sandbox` as the snapshot `name`d. One that's running is stopped first, once its worker has ended
/// and what that worker kept is gone, so its disk is whole and holds nothing of the run that built it.
pub(crate) async fn keep(sandbox: &Sandbox, name: &str) -> Result<Checkpoint, ProviderError> {
    if status(sandbox).await? == SandboxStatus::Running {
        run(sandbox, "clearing what the worker kept", &guest::forget_worker_script(), None).await?;
        sandbox.stop().await.map_err(|e| failed("stopping the sandbox", &e))?;
    }
    let snapshot = sandbox.snapshot(name).await.map_err(|e| failed("keeping the sandbox's disk", &e))?;
    info!(name: "base_image.kept", snapshot = %name, "Kept a sandbox's disk as a base image");
    Ok(snapshot.checkpoint)
}

/// Refused by microsandbox while a sandbox is being made from it, so the hub asks again.
pub(crate) async fn remove(name: &str) -> Result<(), ProviderError> {
    let Some(snapshot) = kept(name).await? else { return Ok(()) };
    let removed = snapshot.remove().await.map_err(|e| failed("removing the base image", &e))?;
    info!(name: "base_image.removed", snapshot = %name, left = ?removed.warnings, "Removed a base image");
    Ok(())
}
