use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::model::{GhLogin, GithubAccountId, GithubSignInId, GithubToken, MachineLogins, ProjectId, Rev, WorkspaceId};

/// The hub never sends the token back. Without `id`, it makes a new account, which becomes the default if it's the
/// first. With `id`, it renews that account's login in place, keeping it the default if it was. A token the hub holds
/// already changes nothing, without asking GitHub. *Unconfirmed:* finding the account of a token the hub holds without
/// asking GitHub.
///
/// Refused with `Conflict` when another account holds the token, or it's another GitHub user's than `id`'s.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountConnect {
    pub token: GithubToken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<GithubAccountId>,
}

// gh and GitHub each have 15 seconds, and a renewed token can need both again.
pub const LOGIN_TIMEOUT: Duration = Duration::from_secs(65);

#[rrpc::service]
pub trait GithubLogins {
    /// Includes environment tokens, as agents on the local provider see them.
    #[rpc(timeout = LOGIN_TIMEOUT)]
    fn machine_logins() -> Query<MachineLogins>;

    /// The login gh can supply as a hub account, ignoring environment tokens.
    #[rpc(timeout = LOGIN_TIMEOUT)]
    fn gh_login() -> Query<GhLogin>;

    /// The hub verifies the token with GitHub. The records feed carries the account and any new default.
    #[rpc(timeout = LOGIN_TIMEOUT)]
    fn connect_gh() -> Command<ConnectGh>;
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
pub enum ConnectGh {
    #[n(1)]
    Connected,
    #[n(2)]
    Conflict(#[n(1)] String),
    #[n(3)]
    Invalid(#[n(1)] String),
    #[n(4)]
    Unavailable(#[n(1)] String),
}

/// Forgets the account and its login, and answers with its record as it last was. Disconnecting the default leaves no
/// default. The token isn't revoked on GitHub.
///
/// A GitHub App's installation keeps its record, with no login, since the hub's looks for where the app is
/// installed would otherwise connect it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountDisconnect {
    pub id: GithubAccountId,
}

/// None clears the default for projects following it. A selected login must be usable now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubAccountSetDefault {
    #[serde(default)]
    pub account: Option<GithubAccountId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    /// With targets, apply the saved default to these workers. A different current default is a conflict.
    pub apply_to: Vec<WorkspaceId>,
}

/// Preview exactly which running workspaces would change login. A later edit can target only
/// those workspaces, even if another worker starts while the person decides.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "change", rename_all = "snake_case")]
pub enum GithubLoginPreview {
    Project { project: ProjectId, account: Option<GithubAccountId> },
    Account { account: GithubAccountId },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubLoginTargets {
    pub workspaces: Vec<WorkspaceId>,
}

/// Save an override, or follow the hub default with None. With targets, apply the effective account
/// only if it still matches the saved choice and the workspace still belongs to this project.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProjectGithubSet {
    pub project: ProjectId,
    pub expected: Rev,
    pub account: Option<GithubAccountId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apply_to: Vec<WorkspaceId>,
}

/// Starts signing in through GitHub's device flow, which the hub follows whether or not any client is there. Approved,
/// it makes an account, or renews the login of the same GitHub user's signed-in account, but not one held by a token.
/// Starting one removes every sign-in that has ended. Refused with `Conflict` when as many sign-ins as may wait at once
/// are waiting.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubSignInStart {
    pub id: GithubSignInId,
}

/// One GitHub has approved meanwhile stays approved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GithubSignInCancel {
    pub id: GithubSignInId,
}
