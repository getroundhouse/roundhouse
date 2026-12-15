use serde::{Deserialize, Serialize};

use crate::model::{GithubAccountId, GithubSignInId, GithubToken, ProjectId, Rev, WorkspaceId};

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

/// Asks for `gh`'s login on the hub's machine, without its token. The hub asks each time, and keeps nothing of it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubGhLogin;

/// Who `gh` and the SSH key on the hub's machine are on GitHub, which is who agents on the local provider are there.
/// The hub reads them each time it's asked, and never refuses for what it read, which says what it couldn't tell.
/// *Unconfirmed:* reading them only when asked.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HubMachineLogins;

/// The hub keeps only which user `gh`'s login is for, and reads its token from `gh` each time it checks its logins.
/// Refused with `Conflict` when there's no `gh` or it isn't logged in to github.com.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GithubAccountConnectGh;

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
