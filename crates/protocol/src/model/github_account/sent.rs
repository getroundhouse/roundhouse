use serde::{Deserialize, Serialize};

use super::super::GithubAccountId;

/// What the hub sends workers as their git credential, without the token. A client draws whether agents can push from
/// this, not from an account's record and its own clock, which can't see what the hub does. A renewal that changes
/// only the token doesn't change it. *Unconfirmed:* on the settings, and what it says of a block.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SentCredential {
    /// No default, so workers are sent a block saying `reason`. *Unconfirmed.*
    NoAccount { reason: String },
    /// The default's login, which can be used.
    Account { account: GithubAccountId },
    /// The default's login can't be used, for `why`. `reason` says what to do, as git says it as it refuses a push.
    Blocked { account: GithubAccountId, why: UnusableLogin, reason: String },
    #[serde(other)]
    Unknown,
}

impl SentCredential {
    /// The default and what's sent for it are written one after the other, so a copy of the settings read between has
    /// a default this isn't for yet.
    pub fn is_for(&self, default: Option<&GithubAccountId>) -> bool {
        match self {
            SentCredential::NoAccount { .. } => default.is_none(),
            SentCredential::Account { account } | SentCredential::Blocked { account, .. } => default == Some(account),
            SentCredential::Unknown => false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UnusableLogin {
    Disconnected,
    /// A token's that has ended.
    Ended,
    /// A sign-in's or an installation's token that has ended, which the hub is making the next of.
    Renewing,
    SignInAgain,
    /// Its file holds a login in a form only a newer build reads.
    Newer,
    Unreadable,
    /// `gh` on the hub's machine is logged out or missing, or GitHub refused its token.
    GhLoggedOut,
    /// `gh` on the hub's machine is logged in as another user now.
    GhOtherUser,
    /// The hub couldn't read `gh`'s login lately, or hasn't since it started.
    GhUnread,
    #[serde(other)]
    Unknown,
}
