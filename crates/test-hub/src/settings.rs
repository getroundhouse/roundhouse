use hub::GithubStandIn;
use protocol::client::accounts::{AgentAccountsClient, Choice, ChoiceOutcome};
use protocol::client::aws::{AwsClient, SaveAwsRole};
use protocol::client::github_accounts::{GithubAccountDisconnect, GithubAccountSetDefault};
use protocol::client::roundhouse_link::PublicAddressStanding;
use protocol::client::switches::{SetOutcome, Switch, Switches};
use protocol::model::{
    Account, AccountDefault, AwsRole, GithubAccount, GithubAccountId, GithubApp, GithubSettings, GithubSignIn,
    GithubToken, HubSettings, ProjectId,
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

    /// Turns the public address on as a client does, and has the hub say it stands like this.
    pub fn turn_on_public_address(&self, standing: PublicAddressStanding) {
        let client = self.connector_with_seven()(&"test".into()).unwrap();
        assert_eq!(client.set_switch(Switch::PublicAddress, true).unwrap(), SetOutcome::Applied);
        self.hub.say_of_public_address(standing, false);
    }

    /// Saves a project's AWS role as a client does.
    pub fn set_aws_role(&self, project: &ProjectId, role: Option<AwsRole>) {
        let expected = self.hub.store().aws_role(project).unwrap();
        let edit = SaveAwsRole { project: project.clone(), expected, role };
        let client = self.connector_with_seven()(&"test".into()).unwrap();
        client.send(|api: AwsClient| api.save_role(edit)).wait().unwrap().unwrap();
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
        let before = Switches::from(&now);
        let after = Switches::from(&settings);
        let client = self.connector_with_seven()(&"test".into()).unwrap();
        for setting in [
            Switch::KeepAwake,
            Switch::AllowAskedInFullAccess,
            Switch::Browser,
            Switch::Computer,
            Switch::CodexApps,
            Switch::LocalProjectGithub,
            Switch::AutomaticUpdates,
        ] {
            if after.value(setting) != before.value(setting) {
                assert_eq!(
                    client.set_switch(setting, after.value(setting).unwrap_or(false)).unwrap(),
                    SetOutcome::Applied
                );
            }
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

    /// Automatic keeps the fixed account, so choose that account first.
    pub fn set_default(&self, default: &AccountDefault) -> HubSettings {
        let AccountDefault { agent, account, automatic } = default.clone();
        let client = self.0.connector_with_seven()(&"test".into()).unwrap();
        let choose = |choice| {
            let saved = client.send(|api: AgentAccountsClient| api.set_default(agent, choice)).wait().unwrap();
            assert_eq!(saved, ChoiceOutcome::Saved);
        };
        choose(Choice::Account(account));
        if automatic {
            choose(Choice::Automatic);
        }
        self.0.hub_settings()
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
