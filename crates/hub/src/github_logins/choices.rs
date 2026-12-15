//! Saving a project account and choosing the hub default share the lock with connection and revocation.

use protocol::client::github_accounts::ProjectGithubSet;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubAccountId, HubSettings, Project, WorkspaceId};

use super::blocks::Unusable;
use super::{GithubLogin, GithubLogins};
use crate::error::internal;
use crate::login_files::Locked;

impl GithubLogins {
    /// Sets the default GitHub account, under the same lock that connects and disconnects, so the login it checks is
    /// still there as it's chosen. Answers with the settings as they are once what workers are sent for it is recorded
    /// too.
    #[cfg(test)]
    pub(crate) fn set_default(&self, account: Option<&GithubAccountId>, now_ms: i64) -> Result<HubSettings, ApiError> {
        self.choose_default(account, &[], now_ms)
    }

    pub(crate) fn choose_project(&self, asked: &ProjectGithubSet, now_ms: i64) -> Result<Project, ApiError> {
        self.changing(now_ms, |files| {
            if let Some(id) = &asked.account {
                self.usable(files, id, now_ms)?;
            }
            if !self.store.set_project_github(asked)? {
                return Err(ApiError::new(
                    ErrorCode::Conflict,
                    "The project or its GitHub account changed. Check it again.",
                ));
            }
            Ok(self.store.get_project(&asked.project)?)
        })
    }

    pub(crate) fn choose_default(
        &self,
        account: Option<&GithubAccountId>,
        apply_to: &[WorkspaceId],
        now_ms: i64,
    ) -> Result<HubSettings, ApiError> {
        self.changing(now_ms, |files| {
            if let Some(id) = account {
                self.usable(files, id, now_ms)?;
            }
            // The follow-up applies the saved default. It must never restore a choice another client replaced.
            if !apply_to.is_empty() && self.store.hub_settings()?.github.and_then(|g| g.account).as_ref() != account {
                return Err(ApiError::new(ErrorCode::Conflict, "The default GitHub account changed. Check it again."));
            }
            self.store.choose_github_default(account, apply_to)?;
            Ok(())
        })?;
        Ok(self.store.hub_settings()?)
    }

    /// Refused with `Conflict`: disconnected, ended, needing signing in again, being renewed, in a form only a newer
    /// build reads, or with no file that holds a token.
    fn usable(&self, files: &Locked<'_, GithubLogin>, id: &GithubAccountId, now_ms: i64) -> Result<(), ApiError> {
        let account = self.record(id)?;
        let name = self.named(&account);
        match self.token_of(files, &account, now_ms)? {
            Ok(_) => Ok(()),
            Err(Unusable::Unreadable(Some(e))) => Err(internal(format!("couldn't read {name}'s login: {e}"))),
            Err(Unusable::Disconnected | Unusable::Ended | Unusable::Unreadable(None)) => {
                let message = format!("{name} needs a login; renew or reconnect it first");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::SignInAgain) => {
                let message = format!("{name} needs signing in with GitHub again first");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::Renewing) => {
                let renewing = if account.installation.is_some() { "token" } else { "sign-in with GitHub" };
                let message = format!("{name}'s {renewing} is being renewed; try again in a minute");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::Newer) => {
                let message = format!("{name}'s login is one only a newer Roundhouse can read");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhLoggedOut(why)) => {
                let message = format!("gh on the hub's machine has no login that works for {name} ({why})");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhOtherUser(now)) => {
                let message = format!("gh on the hub's machine is logged in as {now} now, not {name}");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
            Err(Unusable::GhUnread(_)) => {
                let message = format!("the hub couldn't read gh's login for {name} lately; try again in a minute");
                Err(ApiError::new(ErrorCode::Conflict, message))
            }
        }
    }
}
