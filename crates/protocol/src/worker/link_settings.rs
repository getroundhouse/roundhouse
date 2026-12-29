//! What the hub sets on each connection before it uses the worker for anything else, and again as it changes. The
//! worker keeps each in memory only.

use std::time::Duration;

use super::{AwsSet, GitCredentialSet, ToolServersSet};
use crate::client::ApiError;

/// Covers applying it in memory, or writing credential files and asking git's version, with room for a busy machine.
pub const SET_WITHIN: Duration = Duration::from_secs(10);

/// Sets apply in the order sent, whatever their kind.
pub struct Setting;

impl rrpc::Domain for Setting {
    type Key = ();

    const NAME: &'static str = "link-settings";
}

#[rrpc::service]
pub trait LinkSettings {
    /// Answered once it's applied, as [`GitCredentialSet`] says.
    #[rpc(timeout = SET_WITHIN, ordering = Setting(()))]
    fn set_git_credential(set: GitCredentialSet) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = SET_WITHIN, ordering = Setting(()))]
    fn set_tool_servers(set: ToolServersSet) -> Command<Result<(), ApiError>>;

    #[rpc(timeout = SET_WITHIN, ordering = Setting(()))]
    fn set_aws_role(set: AwsSet) -> Command<Result<(), ApiError>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::GithubToken;
    use crate::worker::{GitCredential, GitIdentity, GithubCredential};

    #[test]
    fn a_credential_arrives_as_it_was_set_and_one_from_a_newer_hub_as_unknown() {
        #[rrpc::message]
        enum Newer {
            #[n(99)]
            Another,
        }

        let identity = GitIdentity { name: "ada[bot]".into(), email: "1+ada[bot]@users.noreply.github.com".into() };
        let account =
            GitCredential { username: "ada".into(), token: GithubToken::new("made-up"), identity: Some(identity) };
        let blocked = GithubCredential::Blocked { reason: "signed out".into() };
        for credential in [GithubCredential::MachineLogin, GithubCredential::Account(account), blocked] {
            let set = GitCredentialSet { credential };
            assert_eq!(rrpc::decode(&rrpc::encode(set.clone()).unwrap()), Ok(set));
        }

        assert_eq!(rrpc::decode(&rrpc::encode(Newer::Another).unwrap()), Ok(GithubCredential::Unknown));
    }
}
