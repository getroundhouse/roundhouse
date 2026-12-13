use std::collections::HashMap;

use protocol::model::{
    GithubAccount, GithubAccountId, GithubApp, GithubAppId, GithubAppSaid, GithubRepositoryName, GithubSignIn,
    GithubSignInId, GithubUser, Linking, Observation, ObservationKey, Reach, Repository, RepositoryId, Unlinked,
};

use super::observed::said;
use super::{GithubName, Snapshot};

#[derive(Debug, Default)]
pub(super) struct GithubListed {
    accounts: HashMap<GithubAccountId, GithubAccount>,
    sign_ins: HashMap<GithubSignInId, GithubSignIn>,
    apps: HashMap<GithubAppId, GithubApp>,
}

impl GithubListed {
    pub(super) fn account(&mut self, account: &GithubAccount) {
        self.accounts.insert(account.id.clone(), account.clone());
    }

    pub(super) fn sign_in(&mut self, sign_in: &GithubSignIn) {
        self.sign_ins.insert(sign_in.id.clone(), sign_in.clone());
    }

    pub(super) fn app(&mut self, app: &GithubApp) {
        self.apps.insert(app.id, app.clone());
    }
}

impl Snapshot {
    /// By username in any case, then by ID, since one GitHub user can be connected more than once. One whose username
    /// isn't known comes after those named, by its user's number. Empty until they've arrived, and from a hub that
    /// keeps none, which its settings tell apart.
    pub fn github_accounts(&self) -> Vec<&GithubAccount> {
        let mut accounts: Vec<&GithubAccount> = self.records.github.accounts.values().collect();
        accounts.sort_by_cached_key(|account| {
            let name = match self.github_username(account) {
                GithubName::Named(name) => Ok(name.as_str().to_lowercase()),
                GithubName::NotKnown(number) => Err(number.get()),
            };
            (name, account.id.clone())
        });
        accounts
    }

    pub fn github_account(&self, id: &GithubAccountId) -> Option<&GithubAccount> {
        self.records.github.accounts.get(id)
    }

    /// Kept while it waits, and once it has ended, until another starts.
    pub fn github_sign_in(&self, id: &GithubSignInId) -> Option<&GithubSignIn> {
        self.records.github.sign_ins.get(id)
    }

    /// In no order.
    pub fn github_sign_ins(&self) -> impl Iterator<Item = &GithubSignIn> {
        self.records.github.sign_ins.values()
    }

    /// By name in any case, then by number. One whose name isn't known comes after those named, by its number.
    pub fn github_apps(&self) -> Vec<&GithubApp> {
        let mut apps: Vec<&GithubApp> = self.records.github.apps.values().collect();
        apps.sort_by_cached_key(|app| {
            (self.github_app_said(app).map(|said| said.name.to_lowercase()).ok_or(()), app.id.get())
        });
        apps
    }

    pub fn github_app(&self, id: GithubAppId) -> Option<&GithubApp> {
        self.records.github.apps.get(&id)
    }

    /// What GitHub says of `app`, as the hub last asked it as the app. `None` while that isn't known, as for an app
    /// whose key is gone.
    pub fn github_app_said<'a>(&'a self, app: &'a GithubApp) -> Option<&'a GithubAppSaid> {
        let held = self.observation(&ObservationKey::GithubAppSaid { app: app.id });
        let Some(Observation::GithubAppSaid { said: app_said, .. }) = held else { return None };
        said(app_said)
    }

    /// Its number, as `#7`, while its name isn't known.
    pub fn github_app_name(&self, app: &GithubApp) -> String {
        self.github_app_said(app).map_or_else(|| format!("#{}", app.id), |said| said.name.clone())
    }

    /// `None` until the hub has asked GitHub.
    pub fn github_app_bot<'a>(&'a self, app: &'a GithubApp) -> Option<&'a GithubUser> {
        let Some(Observation::GithubAppBot { bot, .. }) =
            self.observation(&ObservationKey::GithubAppBot { app: app.id })
        else {
            return None;
        };
        said(bot)
    }

    /// `None` while the hub hasn't checked.
    pub fn github_reach(&self, id: &RepositoryId) -> Option<&Reach> {
        let Some(Observation::RepositoryReach { reach, .. }) =
            self.observation(&ObservationKey::RepositoryReach { repo: id.clone() })
        else {
            return None;
        };
        said(reach)
    }

    pub fn github_owner_picture(&self, owner: &str) -> Option<&str> {
        let key = ObservationKey::GithubOwnerPicture { owner: owner.into() };
        let Some(Observation::GithubOwnerPicture { url, .. }) = self.observation(&key) else { return None };
        said(url).map(String::as_str).filter(|url| protocol::model::public_github_picture(url))
    }

    /// `None` unless it's linked to one and the hub has sent what GitHub says of it.
    pub fn github_name(&self, link: &Linking) -> Option<&GithubRepositoryName> {
        let key = ObservationKey::GithubRepository { id: link.github()?.clone() };
        let Some(Observation::GithubRepository { said: github, .. }) = self.observation(&key) else {
            return None;
        };
        said(github).map(|said| &said.repository)
    }

    /// For repositories that share a name, show GitHub's owner and name where available.
    pub fn repository_label<'a>(&'a self, repo: &'a Repository) -> &'a str {
        if repo.short_name.is_some()
            && let Some(name) = self.github_name(&repo.link)
        {
            return name.as_str();
        }
        &repo.name
    }

    /// Why the repository `id`, whose address names one on github.com, isn't linked to it. `None` while the hub hasn't
    /// asked GitHub, or once it's linked.
    pub fn unlinked(&self, id: &RepositoryId) -> Option<&Unlinked> {
        let Some(Observation::RepositoryUnlinked { why, .. }) =
            self.observation(&ObservationKey::RepositoryUnlinked { repo: id.clone() })
        else {
            return None;
        };
        said(why)
    }
}
