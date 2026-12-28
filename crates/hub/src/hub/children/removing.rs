//! Each worktree removed keeps its branch and its record.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ChildWorktree, GitStatus};
use protocol::worker::{self, RemoveWorkspace, RepoSource};
use tracing::warn;

use crate::hub::Hub;
use crate::worker_link::WorkerLink;

impl Hub {
    /// Each checks again unless forced, since an agent may have written in one before it stopped. One that can't be
    /// removed, forced, is left and logged, as a failing archive script is, so it can't keep the workspace from being
    /// archived.
    pub(in crate::hub) async fn remove_children(
        &self,
        source: &RepoSource,
        link: &WorkerLink,
        own: &str,
        children: &[ChildWorktree],
        force: bool,
    ) -> Result<(), ApiError> {
        for child in children {
            match self.remove_one(source, link, own, child, force).await {
                Ok(()) => {}
                Err(e) if force => {
                    warn!(
                        name: "child.unremoved",
                        path = child.path,
                        error = e.message,
                        "Couldn't remove another worktree"
                    );
                }
                Err(e) => {
                    let left = format!("it couldn't be removed ({}). Archiving with force leaves it there", e.message);
                    let why = if e.code == ErrorCode::NeedsForce { &e.message } else { &left };
                    return Err(ApiError::new(ErrorCode::NeedsForce, within(child, why)));
                }
            }
        }
        Ok(())
    }

    async fn remove_one(
        &self,
        source: &RepoSource,
        link: &WorkerLink,
        own: &str,
        child: &ChildWorktree,
        force: bool,
    ) -> Result<(), ApiError> {
        let removing =
            RemoveWorkspace { source: source.clone(), path: child.path.clone(), force, own: Some(own.into()) };
        link.call(removing).await?;
        let id = child.id.clone();
        self.blocking(move |store| store.child_removed(&id)).await.map(drop)
    }
}

fn within(child: &ChildWorktree, said: &str) -> String {
    format!("In {}: {said}", child.path)
}

pub(in crate::hub) async fn would_lose(
    link: &WorkerLink,
    children: &[ChildWorktree],
    checkout: Option<&str>,
) -> Vec<String> {
    let mut losses = Vec::new();
    for child in children {
        let status = link
            .call(worker::GitStatus { path: child.path.clone(), archive_checkout: checkout.map(str::to_owned) })
            .await;
        if let Some(loss) = archive_would_lose(&status) {
            losses.push(within(child, &loss));
        }
    }
    losses
}

/// `None` for nothing. A status that couldn't be read can't say nothing would be lost, so it says that, and why.
pub(in crate::hub) fn archive_would_lose(status: &Result<GitStatus, ApiError>) -> Option<String> {
    match status {
        Ok(status) => status.loss_if_removed(),
        Err(e) if e.code == ErrorCode::NeedsForce => Some(e.message.clone()),
        Err(e) => Some(format!(
            "Whether archiving would lose work couldn't be read ({}). Archive with force to remove it anyway",
            e.message
        )),
    }
}
