use std::fmt;

use protocol::model::{
    Account, AgentKind, GithubAccount, GithubUserId, GithubUsername, HeardLimits, Observation, ObservationKey,
};

use super::Snapshot;
use super::observed::said;

/// Each part `None` where the login didn't say, or until a worker has read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountIdentity {
    pub model_provider: Option<String>,
    pub plan: Option<String>,
    /// How it's logged in, for a person to read.
    pub login: Option<String>,
    pub email: Option<String>,
}

impl Snapshot {
    /// With no default the worker uses its machine login, which only the worker can check.
    pub fn agents_needing_login(&self, now_ms: i64) -> Vec<AgentKind> {
        let defaults = self.hub_settings().and_then(|s| s.account_defaults.as_deref()).unwrap_or_default();
        defaults
            .iter()
            .filter_map(|choice| {
                let blocked = !choice.automatic
                    && self.account(&choice.account).is_some_and(|account| !account.works_for(choice.agent, now_ms));
                blocked.then_some(choice.agent)
            })
            .collect()
    }

    pub fn account_identity(&self, account: &Account) -> AccountIdentity {
        let key = ObservationKey::AccountIdentity { account: account.id.clone() };
        let held = self.observation(&key);
        let said = if let Some(Observation::AccountIdentity { identity, .. }) = held { said(identity) } else { None };
        let protocol::model::AccountIdentity { model_provider, plan, login, email } = said.cloned().unwrap_or_default();
        AccountIdentity { model_provider, plan, login, email }
    }

    /// Empty until an agent under `account` has heard them.
    pub fn account_limits<'a>(&'a self, account: &'a Account) -> HeardLimits<'a> {
        let key = ObservationKey::AccountLimits { account: account.id.clone() };
        let held = self.observation(&key);
        let said = if let Some(Observation::AccountLimits { limits, .. }) = held { said(limits) } else { None };
        HeardLimits(said.map_or(&[], Vec::as_slice))
    }

    /// The user's number while the username isn't known.
    pub fn github_username<'a>(&'a self, account: &'a GithubAccount) -> GithubName<'a> {
        let key = ObservationKey::GithubUsername { account: account.id.clone() };
        let held = self.observation(&key);
        let said = if let Some(Observation::GithubUsername { username, .. }) = held { said(username) } else { None };
        said.map_or(GithubName::NotKnown(account.user.id), GithubName::Named)
    }

    /// The user or organization the installation `account` is on, or its number while that isn't known. `None` for an
    /// account that isn't an installation.
    pub fn installed_on<'a>(&'a self, account: &'a GithubAccount) -> Option<GithubName<'a>> {
        let installed = account.installation.as_ref()?;
        let key = ObservationKey::InstalledOn { account: account.id.clone() };
        let held = self.observation(&key);
        let said = if let Some(Observation::InstalledOn { on, .. }) = held { said(on) } else { None };
        Some(said.map_or(GithubName::NotKnown(installed.on.id), GithubName::Named))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GithubName<'a> {
    Named(&'a GithubUsername),
    /// The user's ID, until the hub has asked GitHub for their name. Drawn as `#7` wherever a name goes, and what
    /// decides from the name treats it as can't tell.
    NotKnown(GithubUserId),
}

impl<'a> GithubName<'a> {
    pub fn known(self) -> Option<&'a GithubUsername> {
        match self {
            GithubName::Named(name) => Some(name),
            GithubName::NotKnown(_) => None,
        }
    }
}

impl fmt::Display for GithubName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GithubName::Named(name) => f.write_str(name.as_str()),
            GithubName::NotKnown(number) => write!(f, "#{number}"),
        }
    }
}
