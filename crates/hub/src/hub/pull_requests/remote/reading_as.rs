//! A workspace reads GitHub as its project, wherever its worker runs.

use github::{ASK_WITHIN, RateLimit};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccountId, GithubRepositoryName, GithubToken, ProjectId, Workspace};

use super::Hub;
use crate::github_logins::DefaultCredential;
use crate::jobs::Limits;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::hub) struct ReadsAs(pub(in crate::hub) GithubAccountId);

impl std::fmt::Display for ReadsAs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "GitHub account {}", self.0)
    }
}

impl Hub {
    /// A reference followed across the hub has no project. Workspace requests always supply one.
    pub(in crate::hub) fn reading_as(&self, project: Option<&ProjectId>) -> Result<(ReadsAs, GithubToken), ApiError> {
        let login = match project {
            Some(project) => self.project_credential(project),
            None => self.git_credential().borrow().clone(),
        };
        match login {
            DefaultCredential::Account { account, credential, .. } => Ok((ReadsAs(account), credential.token)),
            DefaultCredential::NoAccount { reason }
            | DefaultCredential::Unnamed { reason, .. }
            | DefaultCredential::Blocked { reason, .. } => Err(ApiError::new(ErrorCode::Worker, reason)),
        }
    }

    /// Whether GitHub's limit allows a read nobody waits on, such as of what a chat links to, which leaves the part of
    /// the limit kept for agents and the person.
    pub(in crate::hub) fn may_read_unasked(&self, reads_as: &ReadsAs) -> Result<(), ApiError> {
        self.pull_requests.limits.allows(reads_as, super::Asked::InTurn, self.now_ms()).map_err(|_| {
            ApiError::new(ErrorCode::Worker, "GitHub's limit for reading it is nearly used up until it resets")
        })
    }

    pub(in crate::hub) fn github_said(&self, reads_as: &ReadsAs, rate_limit: Option<RateLimit>) {
        self.pull_requests.limits.said(reads_as, rate_limit);
    }

    pub(in crate::hub) fn read_limits(queries: u32) -> Limits {
        Limits { work: ASK_WITHIN.saturating_mul(queries), after: std::time::Duration::ZERO }
    }

    pub(in crate::hub) async fn on_github(&self, workspace: &Workspace) -> Result<GithubRepositoryName, ApiError> {
        self.github_repository_of(workspace).await?.ok_or_else(|| {
            let message = "the workspace's repository isn't linked to one on github.com, so the hub can't read its pull \
                           requests";
            ApiError::new(ErrorCode::Unavailable, message)
        })
    }
}
