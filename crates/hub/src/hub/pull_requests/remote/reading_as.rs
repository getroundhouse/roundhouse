//! Reads go as the default account wherever the workspace runs, as `docs/decisions/github-on-provisioned-machines.md`
//! says.

use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccountId, GithubRepositoryName, GithubToken, Workspace};

use super::Hub;
use crate::github_logins::DefaultCredential;
use crate::jobs::Limits;
use github::ASK_WITHIN;
use github::RateLimit;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::hub) struct ReadsAs(pub(in crate::hub) GithubAccountId);

impl std::fmt::Display for ReadsAs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the default account, {}", self.0)
    }
}

impl Hub {
    /// The account GitHub is read as, which is the default account. With no default, one that blocks, or one whose
    /// username isn't known yet, it fails as a read that may work later, so a wait goes on waiting.
    pub(in crate::hub) fn reads_as(&self) -> Result<ReadsAs, ApiError> {
        match &*self.git_credential().borrow() {
            DefaultCredential::Account { account, .. } => Ok(ReadsAs(account.clone())),
            DefaultCredential::NoAccount { reason }
            | DefaultCredential::Unnamed { reason, .. }
            | DefaultCredential::Blocked { reason, .. } => Err(ApiError::new(ErrorCode::Worker, reason.clone())),
        }
    }

    /// Fails, as a read that may work later, once the default is another, since it can change back.
    pub(in crate::hub) fn token_of(&self, reads_as: &ReadsAs) -> Result<GithubToken, ApiError> {
        match &*self.git_credential().borrow() {
            DefaultCredential::Account { account, credential, .. } if *account == reads_as.0 => {
                Ok(credential.token.clone())
            }
            DefaultCredential::Account { .. }
            | DefaultCredential::NoAccount { .. }
            | DefaultCredential::Unnamed { .. }
            | DefaultCredential::Blocked { .. } => {
                Err(ApiError::new(ErrorCode::Worker, "the default GitHub account changed as it was read"))
            }
        }
    }

    pub(in crate::hub) fn reading_as(&self) -> Result<(ReadsAs, GithubToken), ApiError> {
        let reads_as = self.reads_as()?;
        let token = self.token_of(&reads_as)?;
        Ok((reads_as, token))
    }

    /// Whether GitHub's limit allows a read nobody waits on, such as of what a chat links to, which leaves the part of
    /// the limit kept for agents and the person.
    pub(in crate::hub) fn may_read_unasked(&self, reads_as: &ReadsAs) -> Result<(), ApiError> {
        self.pull_requests.limits.allows(reads_as, super::Asked::InTurn, crate::store::now_ms()).map_err(|_| {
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
