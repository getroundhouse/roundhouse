use serde::{Deserialize, Serialize};

use crate::model::{GithubToken, GithubUsername};

/// Answered once it's applied, so a process started after the answer has it. Sets apply in the order sent. A running
/// process picks up each set from its next `git` or `gh`, but one started under
/// [`MachineLogin`](GithubCredential::MachineLogin) keeps the machine's login until it next starts. *Unconfirmed:* a
/// set reaching what's running.
///
/// Git older than 2.31 can't read `GIT_CONFIG_COUNT`. In that case or if writing the files fails, the worker
/// answers `Unavailable` and leaves the machine's login in effect. The hub must stop using the worker unless
/// it requested that login.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitCredentialSet {
    #[n(1)]
    pub credential: GithubCredential,
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GithubCredential {
    /// The worker writes nothing that changes what git or `gh` use, so they use the machine's login and git config.
    /// Its wire name is the one hubs and workers already speak.
    #[serde(rename = "machine_own")]
    #[n(1)]
    MachineLogin,
    /// Everything the worker starts uses this for github.com.
    #[n(2)]
    Account(#[n(1)] GitCredential),
    /// Git's request for a credential fails, saying `reason`.
    #[n(3)]
    Blocked {
        #[n(1)]
        reason: String,
    },
    /// Treated as [`Blocked`](GithubCredential::Blocked), rather than push as anyone the hub didn't mean.
    #[serde(other)]
    #[n(4)]
    Unknown,
}

/// Given for github.com whatever username a remote names. For an app's installation, the username is
/// `x-access-token`.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitCredential {
    #[n(1)]
    pub username: GithubUsername,
    #[n(2)]
    pub token: GithubToken,
    /// Set as git's `user.name` and `user.email`, only in a repository with a remote on github.com. `None` from an
    /// older hub, and for an account the hub hasn't asked GitHub about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(3)]
    pub identity: Option<GitIdentity>,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitIdentity {
    #[n(1)]
    pub name: String,
    #[n(2)]
    pub email: String,
}
