use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{GitCredentialSet, GithubCredential};
use tokio::sync::watch;
use tracing::warn;

use super::super::WorkerLink;
use super::Followed;
use crate::github_logins::ProjectCredentials;

pub(in super::super) enum Credential {
    Workspace { worker: watch::Receiver<GithubCredential>, local: bool },
    Project(protocol::model::ProjectId, watch::Receiver<ProjectCredentials>),
    Machine,
}

impl Followed for Credential {
    type Set = GitCredentialSet;

    const CALLED: &'static str = "git credential";

    fn set(&mut self) -> GitCredentialSet {
        let credential = match self {
            Self::Project(id, credentials) => credentials.borrow_and_update().for_project(id).for_workers(),
            Self::Workspace { worker, .. } => worker.borrow_and_update().clone(),
            Self::Machine => GithubCredential::MachineLogin,
        };
        GitCredentialSet { credential }
    }

    fn applied(&mut self, _: &WorkerLink) {}

    async fn changed(&mut self) -> bool {
        match self {
            Self::Project(_, credentials) => credentials.changed().await.is_ok(),
            Self::Workspace { worker, .. } => worker.changed().await.is_ok(),
            Self::Machine => false,
        }
    }

    /// A Local worker that can't apply a project login would otherwise push as the person running the hub.
    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        if let Self::Workspace { worker, local: true } = self
            && !matches!(*worker.borrow(), GithubCredential::MachineLogin)
        {
            return Err(refused);
        }
        let message = &refused.message;
        match refused.code {
            ErrorCode::Unavailable => {
                warn!(
                    name: "worker.credential_unapplied",
                    link = %link,
                    error = message,
                    "A worker couldn't apply its git credential, so what it starts uses its machine's login"
                );
                Ok(())
            }
            // Nothing a worker that applies sets answers, so nothing says what it has applied.
            ErrorCode::VersionMismatch
            | ErrorCode::NotFound
            | ErrorCode::InvalidRequest
            | ErrorCode::Conflict
            | ErrorCode::NeedsForce
            | ErrorCode::NameTaken
            | ErrorCode::Worker
            | ErrorCode::Internal
            | ErrorCode::Unknown
            | ErrorCode::Unauthorized
            | ErrorCode::Unsupported => Err(refused),
        }
    }
}
