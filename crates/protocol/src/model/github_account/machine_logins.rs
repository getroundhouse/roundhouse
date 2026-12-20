use super::super::GithubUsername;

/// Who `gh` and the SSH key on the hub's own machine are on GitHub, which agents on the local provider push as.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineLogins {
    /// `None` when the hub couldn't tell, as when `gh` didn't answer in time.
    #[n(1)]
    pub gh: Option<GhLogin>,
    #[n(2)]
    pub ssh: SshLogin,
}

/// Whose SSH key a machine pushes to github.com with, as GitHub names it to `ssh -T git@github.com`.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SshLogin {
    /// GitHub took the key as `username`'s.
    #[n(1)]
    Key {
        #[n(1)]
        username: GithubUsername,
    },
    /// GitHub took no key from the machine.
    #[n(2)]
    NoKey,
    /// GitHub couldn't be asked, or didn't say.
    #[n(3)]
    CouldntTell,
}

/// Only `gh`'s login: git can push through its own credential helper, or with an SSH key, which this doesn't find.
#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GhLogin {
    /// `username` is as `gh`'s config names it, or as GitHub names a token `gh` takes from its environment, such as
    /// `GH_TOKEN`, which it uses over its own login.
    #[n(1)]
    LoggedIn {
        #[n(1)]
        username: GithubUsername,
        #[n(2)]
        works: GhLoginWorks,
    },
    #[n(2)]
    LoggedOut,
    #[n(3)]
    NotInstalled,
}

/// Whether a `gh` login works, by the HTTP status GitHub answered when the hub asked whose the token is.
/// *Unconfirmed:* how it's said, and a success naming another user being one that can't be told.
#[rrpc::message]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GhLoginWorks {
    /// A success, naming the same user.
    #[n(1)]
    Yes,
    /// 401.
    #[n(2)]
    Refused,
    /// Anything else, such as no answer, 403, a 5xx or another user, or a 401 for a token `gh` renews by itself, whose
    /// time may only be up.
    #[n(3)]
    CouldntTell,
}
