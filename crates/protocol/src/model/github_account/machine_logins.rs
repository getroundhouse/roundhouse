use serde::{Deserialize, Serialize};

use super::super::GithubUsername;

/// Who `gh` and the SSH key on the hub's own machine are on GitHub, which agents on the local provider push as.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MachineLogins {
    /// `None` when the hub couldn't tell, as when `gh` didn't answer in time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gh: Option<GhLogin>,
    pub ssh: SshLogin,
}

/// Whose SSH key a machine pushes to github.com with, as GitHub names it to `ssh -T git@github.com`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SshLogin {
    /// GitHub took the key as `username`'s.
    Key { username: GithubUsername },
    /// GitHub took no key from the machine.
    NoKey,
    /// GitHub couldn't be asked, or didn't say.
    CouldntTell,
    #[serde(other)]
    Unknown,
}

/// `gh`'s alone: git can push through a credential helper of its own, or with an SSH key, which this doesn't find.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GhLogin {
    /// `username` is as `gh`'s config names it, or as GitHub names a token `gh` takes from its environment, such as
    /// `GH_TOKEN`, which it uses over its own login.
    LoggedIn {
        username: GithubUsername,
        #[serde(default)]
        works: GhLoginWorks,
    },
    LoggedOut,
    NotInstalled,
    #[serde(other)]
    Unknown,
}

/// Whether a `gh` login works, by the HTTP status GitHub answered when the hub asked whose the token is.
/// *Unconfirmed:* how it's said, and a success naming another user being one that can't be told.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GhLoginWorks {
    /// A success, naming the same user.
    Yes,
    /// 401.
    Refused,
    /// Anything else, such as no answer, 403, a 5xx or another user, or a 401 for a token `gh` renews by itself, whose
    /// time may only be up.
    CouldntTell,
    /// One a newer peer sent, which this build doesn't know, and what an older one that didn't say reads as.
    #[default]
    #[serde(other)]
    Unknown,
}
