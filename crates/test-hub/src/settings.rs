use hub::GithubStandIn;
use protocol::client::accounts::{AccountSetAutomatic, AccountSetDefault};
use protocol::client::admin::HubConfigure;
use protocol::client::github_accounts::{GithubAccountDisconnect, GithubAccountSetDefault};
use protocol::model::{
    Account, AccountDefault, GithubAccount, GithubAccountId, GithubApp, GithubSettings, GithubSignIn, GithubToken,
    HubSettings, HubSettingsChange,
};

use crate::harness::TestHub;
use crate::runtime;

/// The GitHub accounts and apps the hub holds, and the GitHub it reads. [`TestHub::gh`] is the `gh` program on the
/// hub's machine.
pub struct GithubHandle<'a>(&'a TestHub);

/// The coding agents' accounts the hub holds.
pub struct AccountsHandle<'a>(&'a TestHub);

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl TestHub {
    pub fn github(&self) -> GithubHandle<'_> {
        GithubHandle(self)
    }

    pub fn accounts(&self) -> AccountsHandle<'_> {
        AccountsHandle(self)
    }

    pub fn hub_settings(&self) -> HubSettings {
        self.hub.store().hub_settings().unwrap()
    }

    /// Changes each of the hub's switches that differs as a client does, then its GitHub settings and each account
    /// default given that differs as [`GithubHandle::set_settings`] and [`AccountsHandle::set_default`] do. A default
    /// it doesn't give is left as it is.
    pub fn update_hub_settings(&self, edit: impl FnOnce(&mut HubSettings)) -> HubSettings {
        let now = self.hub_settings();
        let mut settings = now.clone();
        edit(&mut settings);
        let switched = |to: Option<bool>, was: Option<bool>| (to != was).then_some(to.unwrap_or(false));
        let change = HubSettingsChange {
            keep_awake: (settings.keep_awake != now.keep_awake).then_some(settings.keep_awake),
            allow_asked_in_full_access: switched(settings.allow_asked_in_full_access, now.allow_asked_in_full_access),
            browser_on: switched(settings.browser_on, now.browser_on),
            computer_on: switched(settings.computer_on, now.computer_on),
            codex_apps_on: switched(settings.codex_apps_on, now.codex_apps_on),
            auto_update: switched(settings.auto_update, now.auto_update),
            local_project_github: switched(settings.local_project_github, now.local_project_github),
        };
        if change != HubSettingsChange::default() {
            self.ask(HubConfigure { settings: change }).unwrap();
        }
        if settings.github != now.github
            && let Some(github) = &settings.github
        {
            self.github().set_settings(github);
        }
        let chosen = now.account_defaults.unwrap_or_default();
        for default in settings.account_defaults.iter().flatten().filter(|default| !chosen.contains(default)) {
            self.accounts().set_default(default);
        }
        self.hub_settings()
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl AccountsHandle<'_> {
    pub fn add(&self, account: &Account) -> Account {
        self.0.hub.seed_account(account, None).unwrap()
    }

    /// Chooses the default as a client does, so its account needs a login that works now, and then puts chats on
    /// accounts automatically if it says to.
    pub fn set_default(&self, default: &AccountDefault) -> HubSettings {
        let AccountDefault { agent, account, automatic } = default.clone();
        let chosen = self.0.ask(AccountSetDefault { agent, account }).unwrap();
        if automatic { self.0.ask(AccountSetAutomatic { agent }).unwrap() } else { chosen }
    }

    pub fn secrets_holding(&self, needle: &str) -> usize {
        self.0.files.account_secrets.holding(needle)
    }
}

#[expect(clippy::unwrap_used, reason = "in-memory test harness panics loudly on synthetic fixture failures")]
impl<'a> GithubHandle<'a> {
    /// Chooses the default GitHub account as a client does, so its login needs to work now, and the hub works out what
    /// workers are sent.
    pub fn set_default(&self, account: &GithubAccountId) -> HubSettings {
        self.0.ask(GithubAccountSetDefault { apply_to: Vec::new(), account: Some(account.clone()) }).unwrap()
    }

    pub fn set_settings(&self, settings: &GithubSettings) -> HubSettings {
        self.0.hub.seed_github_settings(settings).unwrap()
    }

    pub fn update_settings(&self, edit: impl FnOnce(&mut GithubSettings)) -> HubSettings {
        let mut settings = self.0.hub_settings().github.unwrap_or(GithubSettings {
            account: None,
            sent: None,
            left_to_machine: Vec::new(),
            set_up: Vec::new(),
        });
        edit(&mut settings);
        self.set_settings(&settings)
    }

    /// Disconnects each GitHub account as a client does, which keeps an app's installation until its app is removed.
    pub fn clear_accounts(&self) {
        for account in runtime::block_on(self.0.hub.records()).unwrap().github_accounts {
            self.0.ask(GithubAccountDisconnect { id: account.id }).unwrap();
        }
    }

    pub fn add_account(&self, account: &GithubAccount) -> GithubAccount {
        self.0.hub.seed_github_account(account, None).unwrap()
    }

    pub fn add_account_with_token(&self, account: &GithubAccount, token: &str) -> GithubAccount {
        self.0.hub.seed_github_account(account, Some(GithubToken::new(token))).unwrap()
    }

    pub fn add_app(&self, app: &GithubApp) -> GithubApp {
        self.0.hub.seed_github_app(app).unwrap()
    }

    pub fn add_sign_in(&self, sign_in: &GithubSignIn) -> GithubSignIn {
        self.0.hub.seed_github_sign_in(sign_in).unwrap()
    }

    pub fn secrets_holding(&self, needle: &str) -> usize {
        self.0.files.github_secrets.holding(needle)
    }

    /// What the hub reads GitHub from, when the test's builder gave it one or a script.
    pub fn stand_in(&self) -> Option<&'a GithubStandIn> {
        self.0.github_stand_in.as_ref()
    }
}
