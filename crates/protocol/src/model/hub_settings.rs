use serde::{Deserialize, Serialize};

use super::{AccountId, AgentKind, GithubAccountId, ProviderName, Rev, SentCredential};
use crate::client::updates::Channel;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct HubSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clones: Option<CloneSettings>,
    pub keep_awake: bool,
    /// Older hubs can list a mix of global and project servers without saying which is which.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_tool_servers: bool,
    /// Whether the hub approves tool calls that Claude Code still asks about in full access.
    /// Goes at client protocol 7. Earlier hubs on 6 apply this permission to every agent.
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
    /// Whether Codex chats using the machine's login may use Codex's hosted apps, through its `codex_apps` server.
    /// `None` from a hub from before it could change this, which a client shows no switch for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codex_apps_on: Option<bool>,
    /// Whether a hub installed as a service updates itself once no client of it is in use, as
    /// [`ClientInUse`](crate::client::admin::ClientInUse) says. `None` from a hub that doesn't read the update feed, such
    /// as one a client started, or from before it could, which a client shows no switch for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<Channel>,
    /// Local workers take their project's GitHub login at startup. Older hubs omit this choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_project_github: Option<bool>,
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
    /// Projects without their own choice follow this account.
    #[serde(default)]
    pub account: Option<GithubAccountId>,
    /// It moves the settings' revision only when what's sent changes. `None` until the hub first records what it
    /// sends, and a client works nothing out in its place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<SentCredential>,
    /// Legacy provider lists from older hubs. Current clients use the provider declaration.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_to_machine: Vec<ProviderName>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set_up: Vec<ProviderName>,
}

impl GithubSettings {
    /// `None` unless it was worked out for the current default, which says nothing of whether agents can push.
    pub fn sent_for_default(&self) -> Option<&SentCredential> {
        self.sent.as_ref().filter(|sent| sent.is_for(self.account.as_ref()))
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
    pub codex_apps_on: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_channel: Option<Channel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_project_github: Option<bool>,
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
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CloneSettings {
    #[n(1)]
    pub managed: bool,
    #[n(2)]
    pub folder: Option<String>,
}

impl Default for CloneSettings {
    fn default() -> Self {
        Self { managed: true, folder: None }
    }
}
