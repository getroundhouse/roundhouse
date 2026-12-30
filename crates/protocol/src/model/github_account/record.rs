use serde::{Deserialize, Serialize};

use super::super::{GithubAccountId, GithubUsername, Rev};
use super::{GithubInstallation, GithubUserId};

/// The login itself is in a file of the hub's, never on a record.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubAccount {
    pub id: GithubAccountId,
    /// What GitHub calls the user now is the observation `GithubUsername`.
    pub user: GithubUserNumber,
    /// `None` for an app's installation that was disconnected or uninstalled there.
    #[serde(default)]
    pub held_login: Option<HeldGithubLogin>,
    /// The installation, where the account is one of a GitHub App, whose `user` is its bot. It stays once the
    /// login has gone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installation: Option<GithubInstallation>,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubUser {
    pub id: GithubUserId,
    pub name: GithubUsername,
}

impl GithubUser {
    pub fn number(&self) -> GithubUserNumber {
        GithubUserNumber { id: self.id }
    }
}

/// Written as `{"id":7}`, as a [`GithubUser`] is without its name, since an older client reads an object.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GithubUserNumber {
    pub id: GithubUserId,
}

/// What a record says of the login the hub holds, never the login itself.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldGithubLogin {
    pub how: GithubLoginKind,
    /// By the hub's clock. Connecting or signing in again moves it, and the hub renewing a sign-in's token doesn't.
    /// *Unconfirmed:* the hub's renewal leaving it.
    pub connected_at_ms: i64,
    /// By GitHub's word, on the hub's clock. `None` for one that doesn't end, or whose end this hub couldn't read, and
    /// for an app's installation, whose hourly token the hub remakes, so its record doesn't change every hour.
    /// *Unconfirmed.*
    #[serde(default)]
    pub ends_at_ms: Option<i64>,
    /// Whether it can't be renewed, so the person has to sign in again. Signing in again, or connecting a token,
    /// clears it. *Unconfirmed.*
    #[serde(default)]
    pub needs_sign_in: bool,
}

impl HeldGithubLogin {
    /// Whether the login works at `now_ms`, as far as the record says. GitHub can still refuse it, as when it's been
    /// revoked.
    pub fn works_at(&self, now_ms: i64) -> bool {
        !self.needs_sign_in && self.ends_at_ms.is_none_or(|ends_at_ms| ends_at_ms > now_ms)
    }
}

#[rrpc::message(open)]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GithubLoginKind {
    #[n(1)]
    Token,
    /// A sign-in through the hub's OAuth App. GitHub ends its token after hours, and the hub renews it with a refresh
    /// token.
    #[n(2)]
    SignIn,
    /// The hub makes its token, which lasts an hour, from the app's key, and makes the next before it ends.
    #[n(3)]
    App,
    /// `gh`'s login on the hub's machine. The hub reads its token from `gh` at each check and keeps it only in memory,
    /// so logging `gh` out reaches what workers are sent within a minute.
    #[n(4)]
    Gh,
    #[serde(other)]
    #[n(5)]
    Unknown,
}

crate::tokens!(
    /// The token of a GitHub login, which is all it takes to act as its account on GitHub.
    #[rrpc::message(transparent)]
    GithubToken,
);
