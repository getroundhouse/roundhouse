//! Saved hub preferences. Whether the hub is keeping the machine awake belongs to Hub.status.

use crate::client_to_hub::RPC_TIMEOUT;
use crate::model::{HubSettings, Rev};

#[rrpc::service]
pub trait HubSwitches {
    #[subscription]
    fn current() -> State<Switches, Switches>;

    /// Applying the value also succeeds when it was already set. Read switch values through `current`.
    #[rpc(timeout = RPC_TIMEOUT)]
    fn set(setting: Switch, on: bool) -> Command<SetOutcome>;
}

#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    #[n(1)]
    KeepAwake,
    #[n(2)]
    AllowAskedInFullAccess,
    #[n(3)]
    Browser,
    #[n(4)]
    Computer,
    #[n(5)]
    AutomaticUpdates,
    #[n(6)]
    CodexApps,
    #[n(7)]
    LocalProjectGithub,
    /// Whether to offer models a login's plan runs only on usage credits.
    #[n(8)]
    UsageCreditModels,
    /// Whether the hub answers HTTPS at its public address. `RoundhouseLink.public_address` says whether that works.
    #[n(9)]
    PublicAddress,
    #[n(10)]
    KeepTitlesUpToDate,
    /// Whether workspaces on Local use their project's AWS role, rather than the machine's AWS login.
    #[n(11)]
    LocalProjectAws,
}

#[must_use]
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetOutcome {
    #[n(1)]
    Applied,
    #[n(3)]
    Unavailable,
}

/// An absent preference is unavailable on this hub. It can still be on in storage.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    #[n(1)]
    pub through: Rev,
    #[n(2)]
    pub keep_awake: bool,
    #[n(3)]
    pub allow_asked_in_full_access: Option<bool>,
    #[n(4)]
    pub browser_on: Option<bool>,
    #[n(5)]
    pub computer_on: Option<bool>,
    #[n(6)]
    pub auto_update: Option<bool>,
    #[n(7)]
    pub codex_apps_on: Option<bool>,
    #[n(8)]
    pub local_project_github: Option<bool>,
    #[n(9)]
    pub usage_credit_models: Option<bool>,
    #[n(10)]
    pub public_address_on: Option<bool>,
    #[n(11)]
    pub keep_titles_up_to_date: Option<bool>,
    #[n(12)]
    pub local_project_aws: Option<bool>,
}

impl Switches {
    pub fn value(&self, setting: Switch) -> Option<bool> {
        match setting {
            Switch::KeepAwake => Some(self.keep_awake),
            Switch::AllowAskedInFullAccess => self.allow_asked_in_full_access,
            Switch::Browser => self.browser_on,
            Switch::Computer => self.computer_on,
            Switch::AutomaticUpdates => self.auto_update,
            Switch::CodexApps => self.codex_apps_on,
            Switch::LocalProjectGithub => self.local_project_github,
            Switch::UsageCreditModels => self.usage_credit_models,
            Switch::PublicAddress => self.public_address_on,
            Switch::KeepTitlesUpToDate => self.keep_titles_up_to_date,
            Switch::LocalProjectAws => self.local_project_aws,
        }
    }
}

/// A Client 6 record leaves out preferences available only through `HubSwitches`.
impl From<&HubSettings> for Switches {
    fn from(settings: &HubSettings) -> Self {
        Self {
            through: settings.rev,
            keep_awake: settings.keep_awake,
            allow_asked_in_full_access: settings.allow_asked_in_full_access,
            browser_on: settings.browser_on,
            computer_on: settings.computer_on,
            auto_update: settings.auto_update,
            codex_apps_on: settings.codex_apps_on,
            local_project_github: settings.local_project_github,
            usage_credit_models: None,
            public_address_on: None,
            keep_titles_up_to_date: None,
            local_project_aws: None,
        }
    }
}

impl rrpc::Apply<Self> for Switches {
    fn validate(&self, through: u64) -> rrpc::Result<()> {
        if self.through.get() != through {
            return Err(rrpc::Error::Malformed);
        }
        Ok(())
    }

    fn apply(&mut self, change: Self, through: u64) -> rrpc::Result<()> {
        change.validate(through)?;
        *self = change;
        Ok(())
    }
}
