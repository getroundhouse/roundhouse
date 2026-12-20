//! Accounts, settings and what was read for them, which the hub would need a login, GitHub or an agent to make.

use protocol::capability::settings::ModelCatalog;
use protocol::client::{ApiError, HubNotice};
use protocol::model::{
    Account, GithubAccount, GithubApp, GithubRepositoryName, GithubSettings, GithubSignIn, GithubToken, HubSettings,
    IssueNumber, LoginToken, ModelList, Reference,
};

use super::super::{Hub, observations};
use crate::github_cache::Item;
use crate::store::{Store, StoreError};

impl Hub {
    pub fn seed_account(&self, account: &Account, token: Option<LoginToken>) -> Result<Account, ApiError> {
        self.logins.seed_account(account, token)?;
        let stored = self
            .store
            .account(&account.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "account", id: account.id.to_string() })?;
        self.notify(HubNotice::Account(stored.clone()));
        self.wake_model_catalogs();
        Ok(stored)
    }

    pub fn seed_github_settings(&self, settings: &GithubSettings) -> Result<HubSettings, ApiError> {
        self.store.seed_github_settings(settings)?;
        if settings.sent.is_none() {
            self.github_logins.republish(self.now_ms());
        }
        Ok(self.tell_settings(self.store.hub_settings()?))
    }

    pub fn seed_github_account(
        &self,
        account: &GithubAccount,
        token: Option<GithubToken>,
    ) -> Result<GithubAccount, ApiError> {
        self.github_logins.seed_account(account, token, self.now_ms())?;
        let stored = self
            .store
            .github_account(&account.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "github_account", id: account.id.to_string() })?;
        self.notify(HubNotice::GithubAccount(stored.clone()));
        Ok(stored)
    }

    pub fn seed_github_app(&self, app: &GithubApp) -> Result<GithubApp, ApiError> {
        self.github_logins.seed_app(app, self.now_ms())?;
        let stored = self
            .store
            .github_app(app.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "github_app", id: app.id.get().to_string() })?;
        self.notify(HubNotice::GithubApp(stored.clone()));
        Ok(stored)
    }

    pub fn seed_github_sign_in(&self, sign_in: &GithubSignIn) -> Result<GithubSignIn, ApiError> {
        self.store.seed_github_sign_in(sign_in)?;
        let stored = self
            .store
            .github_sign_in(&sign_in.id)?
            .ok_or_else(|| StoreError::NotFound { kind: "github_sign_in", id: sign_in.id.to_string() })?;
        self.notify(HubNotice::GithubSignIn(stored.clone()));
        Ok(stored)
    }

    pub async fn seed_model_list(&self, list: ModelList, catalog: Option<ModelCatalog>) -> Result<(), ApiError> {
        let changes = self.holding_observations().await;
        if let Some(catalog) = catalog {
            changes.read::<observations::ModelCatalog>(list.key.clone(), catalog, self.now_ms()).await?;
        }
        let rev = self.blocking(Store::next_rev).await?;
        let seeded = self.model_lists.seed(ModelList { rev, ..list }).await;
        self.notify(HubNotice::ModelList(seeded));
        Ok(())
    }

    pub fn set_preflight_stand_in(&self, hook: Option<super::super::PreflightStandIn>) {
        *self.preflight_stand_in.lock() = hook;
    }

    pub async fn reconcile_catalogs(self: &std::sync::Arc<Self>) {
        self.reconcile_model_catalogs().await;
    }

    pub fn start_catalog_watcher(self: &std::sync::Arc<Self>) -> tokio::task::JoinHandle<()> {
        tokio::spawn(std::sync::Arc::clone(self).watch_model_catalogs())
    }

    pub fn wake_catalogs(&self) {
        self.wake_model_catalogs();
    }

    pub fn seed_github_cache_summary(
        &self,
        repository: &GithubRepositoryName,
        number: IssueNumber,
        found: Option<Reference>,
        read_at_ms: i64,
    ) {
        self.github_cache.keep(vec![(Item::new(repository, number), Ok(found))], read_at_ms);
    }
}
