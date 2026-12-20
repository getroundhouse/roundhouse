//! GitHub is asked between turns at the logins' lock, never under it.

use std::sync::Arc;

use github::{GithubAppKey, Installation, Minted};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubApp, GithubAppId, GithubUser};
use tracing::{error, warn};

use super::super::{Hub, off_thread};
use crate::github_logins::{GithubAccountChange, InstallationToken, Looked, MintDue, PROFILE_READ_EVERY};
use crate::hub::{GithubAppBot, GithubAppSaid, InstalledOn};
use crate::store::StoreError;

impl Hub {
    /// Refused with GitHub's first failure, which leaves what was connected before it, and when the app's key is gone
    /// or can't be read.
    pub(super) async fn look_at_app(&self, id: GithubAppId, by_person: bool) -> Result<GithubApp, ApiError> {
        let logins = Arc::clone(&self.github_logins);
        let (_, key) = off_thread(move || logins.app_key(id)).await?;
        self.read_app(id, &key).await?;
        let bot = self.app_bot(id).await?;
        let logins = Arc::clone(&self.github_logins);
        let before = off_thread(move || logins.installation_logins(id)).await?;
        let found = self.github.installations(id, &key).await?;
        self.installations_named(id, &found).await;
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        let Looked { connect, forgot } =
            off_thread(move || logins.installations_found(&before, &found, by_person, clock.now_ms())).await?;
        for account in forgot {
            self.announce_github_account(GithubAccountChange { account, changed: true, settings: None });
        }
        for installation in connect {
            let Minted::Token { token, ends_at_ms } = self.github.installation_token(id, &key, installation.id).await?
            else {
                continue;
            };
            let token = InstallationToken { token, token_ends_at_ms: ends_at_ms };
            let (logins, told, connected_at_ms, on) =
                (Arc::clone(&self.github_logins), bot.clone(), self.now_ms(), installation.on.name.clone());
            let connecting =
                move || logins.connect_installation(id, &told, &installation, token, by_person, connected_at_ms);
            if let Some(change) = off_thread(connecting).await? {
                let account = change.account.id.clone();
                let change = self.github_user_connected(change, bot.clone(), None, connected_at_ms).await;
                self.observation_read::<InstalledOn>(account, on, connected_at_ms).await;
                self.workers_sent_again(id).await;
                self.announce_github_account(change);
            }
        }
        self.app_record(id).await
    }

    /// Asked at once when the hub doesn't know it, and a day after it last asked, so an app renamed or moved on GitHub
    /// shows as it is. A failure refuses the look only while the hub knows nothing, since it can't tell which
    /// installation is on the app's owner, nor its bot.
    async fn read_app(&self, id: GithubAppId, key: &GithubAppKey) -> Result<(), ApiError> {
        let asked_at_ms = self.now_ms();
        let every = i64::try_from(PROFILE_READ_EVERY.as_millis()).unwrap_or(i64::MAX);
        let read_at_ms = self.observations.read_at::<GithubAppSaid>(&id);
        if read_at_ms.is_some_and(|read_at_ms| read_at_ms > asked_at_ms.saturating_sub(every)) {
            return Ok(());
        }
        match self.github.app(id, key).await {
            Ok(said) => self.observation_read::<GithubAppSaid>(id, said, asked_at_ms).await.result(),
            Err(e) if read_at_ms.is_some() => {
                warn!(
                    name: "github.app_unasked",
                    app = %id,
                    error = e.message,
                    "Couldn't ask GitHub what it says of an app, so what it said before stands"
                );
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    async fn app_bot(&self, id: GithubAppId) -> Result<GithubUser, ApiError> {
        if let Some(bot) = self.observations.value_of::<GithubAppBot>(&id) {
            return Ok(bot);
        }
        let Some(said) = self.observations.value_of::<GithubAppSaid>(&id) else {
            return Err(ApiError::new(ErrorCode::Unavailable, "GitHub hasn't said what it calls the app yet"));
        };
        let asked_at_ms = self.now_ms();
        let bot = self.github.bot(&said.slug).await?;
        self.observation_read::<GithubAppBot>(id, bot.clone(), asked_at_ms).await.result()?;
        Ok(bot)
    }

    async fn installations_named(&self, id: GithubAppId, found: &[Installation]) {
        let accounts = match self.blocking(move |store| store.installation_accounts(id)).await {
            Ok(accounts) => accounts,
            Err(e) => {
                return warn!(
                    name: "github.installation_accounts_unread",
                    app = %id,
                    error = e.message,
                    "Couldn't read an app's installations' accounts"
                );
            }
        };
        let read_at_ms = self.now_ms();
        for (account, _) in accounts {
            let Some(installed) = &account.installation else { continue };
            let Some(listed) = found.iter().find(|listed| listed.on.id == installed.on.id) else { continue };
            self.observation_read::<InstalledOn>(account.id, listed.on.name.clone(), read_at_ms).await;
        }
        self.workers_sent_again(id).await;
    }

    /// Works out again what workers are sent, since what they're sent, and the check of reach, say where the default's
    /// installation is.
    async fn workers_sent_again(&self, id: GithubAppId) {
        let (logins, clock) = (Arc::clone(&self.github_logins), self.clock().clone());
        if let Err(e) = off_thread(move || logins.heard_of(clock.now_ms())).await {
            warn!(
                name: "github.sent_not_worked_out",
                app = %id,
                error = e.message,
                "Couldn't work out what workers are sent again"
            );
        }
    }

    pub(super) async fn app_record(&self, id: GithubAppId) -> Result<GithubApp, ApiError> {
        let found = self.blocking(move |store| store.github_app(id)).await?;
        Ok(found.ok_or_else(|| StoreError::NotFound { kind: "GitHub App", id: id.to_string() })?)
    }

    /// One GitHub doesn't make is said in the log and left for the next check, so a default whose token ends meanwhile
    /// blocks, saying the next is being made.
    pub(in super::super) async fn mint(&self, due: MintDue) {
        let minted = match self.github.installation_token(due.app, &due.key, due.installation).await {
            Ok(minted) => minted,
            Err(e) => {
                warn!(
                    name: "github.installation_token_unmade",
                    account = %due.account,
                    error = e.message,
                    "Couldn't make an installation's token, so the next check will"
                );
                return;
            }
        };
        let (logins, minted_at_ms) = (Arc::clone(&self.github_logins), self.now_ms());
        match off_thread(move || logins.minted(&due, minted, minted_at_ms)).await {
            Ok(Some(change)) => {
                self.announce_github_account(change);
            }
            Ok(None) => {}
            Err(e) => {
                error!(
                    name: "github.installation_token_unkept",
                    error = e.message,
                    "Couldn't keep an installation's new token"
                );
            }
        }
    }

    /// Says in the log what failed, for the next check to try again. *Unconfirmed:* looking at every check, as well as
    /// when a client asks.
    pub(in super::super) async fn look_by_itself(&self, id: GithubAppId) {
        if let Err(e) = self.look_at_app(id, false).await {
            warn!(
                name: "github.app_not_looked_for",
                app = %id,
                error = e.message,
                "Couldn't look for where a GitHub App is installed"
            );
        }
    }
}
