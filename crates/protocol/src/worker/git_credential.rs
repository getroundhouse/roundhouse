use serde::{Deserialize, Serialize};

use super::{Request, WorkerRequest};
use crate::model::{GithubToken, GithubUsername};

/// Answered once it's applied, so a process started after the answer has it. Sets apply in the order sent. A running
/// process picks up each set from its next `git` or `gh`, but one started under
/// [`MachineLogin`](GithubCredential::MachineLogin) keeps the machine's login until it next starts. *Unconfirmed:* a
/// set reaching what's running.
///
/// A worker whose git is older than 2.31, the first to read `GIT_CONFIG_COUNT`, or that can't write its files, answers
/// `Unavailable`, and what it starts uses the machine's login.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitCredentialSet {
    pub credential: GithubCredential,
}

impl Request for GitCredentialSet {
    type Reply = ();

    fn into_request(self) -> WorkerRequest {
        WorkerRequest::GitCredentialSet(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GithubCredential {
    /// The worker writes nothing that changes what git or `gh` use, so they use the machine's login and git config.
    /// Its wire name is the one hubs and workers already speak.
    #[serde(rename = "machine_own")]
    MachineLogin,
    /// Everything the worker starts uses this for github.com.
    Account(GitCredential),
    /// Git's request for a credential fails, saying `reason`.
    Blocked { reason: String },
    /// Treated as [`Blocked`](GithubCredential::Blocked), rather than push as anyone the hub didn't mean.
    #[serde(other)]
    Unknown,
}

/// Given for github.com whatever username a remote names. For an app's installation, the username is
/// `x-access-token`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitCredential {
    pub username: GithubUsername,
    pub token: GithubToken,
    /// Set as git's `user.name` and `user.email`, only in a repository with a remote on github.com. `None` from an
    /// older hub, and for an account the hub hasn't asked GitHub about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<GitIdentity>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GitIdentity {
    pub name: String,
    pub email: String,
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;

    fn credential(token: String) -> impl Strategy<Value = GithubCredential> {
        let identity = proptest::option::of(("[a-z][a-z0-9-]{0,30}", 1..u64::MAX).prop_map(|(slug, id)| GitIdentity {
            name: format!("{slug}[bot]"),
            email: format!("{id}+{slug}[bot]@users.noreply.github.com"),
        }));
        let account = ("[a-z][a-z0-9-]{0,38}", identity).prop_map(move |(username, identity)| {
            GithubCredential::Account(GitCredential {
                username: username.into(),
                token: GithubToken::new(&token),
                identity,
            })
        });
        let blocked = ".{0,40}".prop_map(|reason| GithubCredential::Blocked { reason });
        prop_oneof![Just(GithubCredential::MachineLogin), account, blocked]
    }

    fn setting() -> impl Strategy<Value = GitCredentialSet> {
        let token = "(ghp_|gho_|ghu_|ghs_|github_pat_)[A-Za-z0-9_]{8,60}";
        token.prop_flat_map(|token| credential(token).prop_map(|credential| GitCredentialSet { credential }))
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn a_credential_reads_back_as_it_was_set(set in setting()) {
            let written = serde_json::to_string(&set.clone().into_request()).unwrap();

            prop_assert_eq!(serde_json::from_str::<WorkerRequest>(&written).unwrap(), set.into_request());
        }
    }
}
