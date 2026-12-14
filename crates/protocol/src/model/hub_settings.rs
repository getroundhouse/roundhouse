use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, GithubAccountId, ProviderName, Rev, SentCredential};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clones: Option<CloneSettings>,
    pub keep_awake: bool,
    /// Whether it allows a tool's use itself when an agent with full access asks anyway, as Claude's CLI does before
    /// a command it can't check. `None` where that's not known, which a client shows as off and doesn't let be
    /// changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_asked_in_full_access: Option<bool>,
    /// Whether agents can use the hub's browser, which reaches whatever the hub's machine does. `None` from a hub that
    /// can't run one, as on a machine Chrome for Testing has no build for, or that's from before it could, which a
    /// client shows no switch for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_on: Option<bool>,
    /// Whether agents may use the apps of the machine their workspace's worker runs on, through the `computer` server.
    /// `None` from a hub from before they could, which a client shows no switch for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer_on: Option<bool>,
    /// Whether a hub installed as a service updates itself once no client of it is in use, as
    /// [`ClientInUse`](crate::client::admin::ClientInUse) says. `None` from a hub that doesn't read the update feed, such
    /// as one a client started, or from before it could, which a client shows no switch for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// `None` where they're not known, which shows no row to choose them in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_defaults: Option<Vec<AccountDefault>>,
    /// `None` from a hub that keeps no GitHub accounts, which is how a client tells it from one that holds none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<GithubSettings>,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubSettings {
    /// The account the hub reads GitHub as, and agents push as, wherever Roundhouse sets up GitHub. `None` means the
    /// hub reads nothing of GitHub. Only connecting the first account and
    /// [`GithubAccountSetDefault`](crate::client::github_accounts::GithubAccountSetDefault) change it, so a default
    /// whose login is disconnected or has ended stays the default.
    #[serde(default)]
    pub account: Option<GithubAccountId>,
    /// It moves the settings' revision only when what's sent changes. `None` until the hub first records what it
    /// sends, and a client works nothing out in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<SentCredential>,
    /// The providers whose workers are given none of the default: the local provider, and any other whose entry in the
    /// hub's providers file says so. *Unconfirmed.*
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_to_machine: Vec<ProviderName>,
    /// In the order the hub has them. Empty when it sets GitHub up on no provider, as with only the local one.
    /// *Unconfirmed.*
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_up: Vec<ProviderName>,
}

impl GithubSettings {
    /// `None` unless it was worked out for the current default, which says nothing of whether agents can push.
    pub fn sent_for_default(&self) -> Option<&SentCredential> {
        self.sent.as_ref().filter(|sent| sent.is_for(self.account.as_ref()))
    }

    pub fn sets_up(&self, provider: &ProviderName) -> bool {
        !self.left_to_machine.contains(provider)
    }
}

/// One left out is left as it is.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct HubSettingsChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_awake: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_asked_in_full_access: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer_on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
}

/// The account a chat of one agent kind on none is put on as its agent first launches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AccountDefault {
    pub agent: AgentKind,
    /// While `automatic`, it's the one chosen before.
    pub account: AccountId,
    /// Whether the kind's chats are put on whichever login added for it has the most of its week to spare.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub automatic: bool,
}

/// The last parent folder remains available after switching back to managed clones.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CloneSettings {
    pub managed: bool,
    pub folder: Option<String>,
}

impl Default for CloneSettings {
    fn default() -> Self {
        Self { managed: true, folder: None }
    }
}
