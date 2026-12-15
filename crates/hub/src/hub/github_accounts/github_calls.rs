use std::sync::Arc;

use protocol::client::github_accounts::{
    GithubAccountConnect, GithubAccountSetDefault, GithubLoginPreview, GithubLoginTargets,
};
use protocol::client::{ApiError, HubNotice};
use protocol::model::{GithubAccount, GithubAccountId, HubSettings, RecordKey};
use tracing::error;

use super::super::{Hub, off_thread};
use crate::github_logins::{Connect, Disconnected, GithubAccountChange};
use crate::store::GithubRemoved;

impl Hub {
    /// GitHub is asked between two turns at the logins' lock, never under it, so a GitHub that doesn't answer holds up
    /// only this.
    pub(crate) async fn github_account_connect(&self, asked: GithubAccountConnect) -> Result<GithubAccount, ApiError> {
        let connect = Arc::new(Connect::new(asked, self.now_ms())?);
        let (logins, before) = (Arc::clone(&self.github_logins), Arc::clone(&connect));
        if let Some(held) = off_thread(move || logins.held(&before)).await? {
            return Ok(self.announce_github_account(held));
        }
        let owner = Arc::new(self.github.token_owner(connect.token()).await?);
        let (logins, connecting, told) = (Arc::clone(&self.github_logins), Arc::clone(&connect), Arc::clone(&owner));
        let change = off_thread(move || logins.connect(&connecting, &told)).await?;
        let (user, profile) = (owner.user.clone(), owner.profile.clone());
        let change = self.github_user_connected(change, user, Some(profile), connect.connected_at_ms()).await;
        Ok(self.announce_github_account(change))
    }

    /// A removed account's reply is its record as it last was, as a removal's always is.
    pub(crate) async fn github_account_disconnect(&self, id: GithubAccountId) -> Result<GithubAccount, ApiError> {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        match off_thread(move || logins.disconnect(&id, clock.now_ms())).await? {
            Disconnected::Kept(change) => Ok(self.announce_github_account(change)),
            Disconnected::Removed(GithubRemoved { account, rev, settings }) => {
                self.notify(HubNotice::Removed { record: RecordKey::GithubAccount { id: account.id.clone() }, rev });
                if let Some(settings) = settings {
                    self.notify(HubNotice::HubSettings(settings));
                }
                self.github_account_observations_gone(&account.id).await;
                Ok(account)
            }
        }
    }

    pub(crate) async fn github_login_preview(&self, asked: GithubLoginPreview) -> Result<GithubLoginTargets, ApiError> {
        let mut workspaces = self.blocking(move |store| store.login_changes(&asked)).await?;
        let workers = self.workers.lock();
        workspaces.retain(|id| workers.get(id).is_some_and(|link| link.is_open()));
        Ok(GithubLoginTargets { workspaces })
    }

    pub(crate) async fn project_github_set(
        &self,
        asked: protocol::client::github_accounts::ProjectGithubSet,
    ) -> Result<protocol::model::Project, ApiError> {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let project = off_thread(move || logins.choose_project(&asked, clock.now_ms())).await?;
        self.notify(HubNotice::Project(project.clone()));
        Ok(project)
    }

    pub(crate) async fn github_account_set_default(
        &self,
        asked: GithubAccountSetDefault,
    ) -> Result<HubSettings, ApiError> {
        let (logins, chosen, clock) = (Arc::clone(&self.github_logins), asked.account, self.clock().clone());
        let settings =
            off_thread(move || logins.choose_default(chosen.as_ref(), &asked.apply_to, clock.now_ms())).await?;
        Ok(self.tell_settings(settings))
    }

    /// Makes the GitHub logins' files and the GitHub accounts agree, then reads `gh` while an account holds its login,
    /// since its token is kept only in memory, so the agents an earlier hub left aren't blocked until the first check.
    pub(in super::super) async fn tidy_github_logins(&self) {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        if let Err(e) = off_thread(move || logins.tidy(clock.now_ms())).await {
            error!(
                name: "github.files_disagree",
                error = e.message,
                "Couldn't make the GitHub logins' files and the GitHub accounts agree"
            );
        }
        // Of each account tidying removed.
        self.observations_of_no_github_account_gone().await;
        let logins = Arc::clone(&self.github_logins);
        match off_thread(move || logins.holds_gh()).await {
            Ok(true) => self.read_gh().await,
            Ok(false) => {}
            Err(e) => {
                error!(
                    name: "github.gh_holder_unread",
                    error = e.message,
                    "Couldn't tell whether an account holds gh's login"
                );
            }
        }
    }

    pub(in super::super) fn announce_github_account(&self, change: GithubAccountChange) -> GithubAccount {
        let GithubAccountChange { account, changed, settings } = change;
        if changed {
            self.notify(HubNotice::GithubAccount(account.clone()));
            // It may see a repository no account could before.
            self.links.wanted.notify_one();
        }
        if let Some(settings) = settings {
            self.notify(HubNotice::HubSettings(settings));
        }
        account
    }
}
