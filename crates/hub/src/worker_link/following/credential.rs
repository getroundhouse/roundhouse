use protocol::client::{ApiError, ErrorCode};
use protocol::worker::{GitCredentialSet, GithubCredential};
use tokio::sync::watch;
use tracing::warn;

use super::super::WorkerLink;
use super::Followed;
use crate::github_logins::ProjectCredentials;

pub(super) enum Credential {
    Workspace { worker: watch::Receiver<GithubCredential>, sent_machine: bool },
    Project(protocol::model::ProjectId, watch::Receiver<ProjectCredentials>),
    Machine,
}

impl Followed for Credential {
    type Set = GitCredentialSet;

    const CALLED: &'static str = "git credential";

    fn set(&mut self) -> GitCredentialSet {
        let credential = match self {
            Self::Project(id, credentials) => credentials.borrow_and_update().for_project(id).for_workers(),
            Self::Workspace { worker, sent_machine } => {
                // A newer choice can arrive before the worker answers. Judge the refusal against what we sent.
                let credential = worker.borrow_and_update().clone();
                *sent_machine = matches!(credential, GithubCredential::MachineLogin);
                credential
            }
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

    fn refused(&mut self, link: &WorkerLink, refused: ApiError) -> Result<(), ApiError> {
        // Unavailable leaves the machine's login in effect. Only an explicit request for it can accept that.
        if refused.code != ErrorCode::Unavailable
            || !matches!(self, Self::Machine | Self::Workspace { sent_machine: true, .. })
        {
            return Err(refused);
        }
        warn!(
            name: "worker.credential_unapplied",
            link = %link,
            error = refused.message,
            "The worker reported a problem setting up the requested machine login"
        );
        Ok(())
    }
}
