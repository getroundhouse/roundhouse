use protocol::model::{GithubAccountId, GithubUsername, InstalledApp, SentCredential, UnusableLogin};
use protocol::worker::{GitCredential, GithubCredential};

/// Worked out in one place, so what workers are sent, who GitHub knows the account as, and what the hub's settings say
/// can't disagree. Never one from a newer hub, which only a worker can be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DefaultCredential {
    /// No default, so the hub reads nothing of GitHub, and workers are sent a block saying `reason`.
    NoAccount { reason: String },
    /// For an app's installation, whose git username is `x-access-token`, `username` is its bot, with where the app is
    /// installed.
    Account {
        account: GithubAccountId,
        credential: GitCredential,
        username: GithubUsername,
        installation: Option<InstalledApp>,
    },
    /// Its username isn't known yet, so workers are sent a block saying `reason` until the hub has asked GitHub, which
    /// it does as it starts. The hub decides nothing from it. *Unconfirmed:* a block, rather than waiting to send
    /// workers anything.
    Unnamed { account: GithubAccountId, reason: String },
    /// `account` is `None` when the hub couldn't read which is the default.
    Blocked { reason: String, account: Option<GithubAccountId>, why: UnusableLogin },
}

impl DefaultCredential {
    pub(crate) fn for_workers(&self) -> GithubCredential {
        match self {
            DefaultCredential::Account { credential, .. } => GithubCredential::Account(credential.clone()),
            DefaultCredential::NoAccount { reason }
            | DefaultCredential::Unnamed { reason, .. }
            | DefaultCredential::Blocked { reason, .. } => GithubCredential::Blocked { reason: reason.clone() },
        }
    }

    /// What's recorded of the default credential, without the token, so a renewal that changes only the token changes
    /// nothing of it. `None` when the hub couldn't read which is the default.
    pub(crate) fn recorded(&self) -> Option<SentCredential> {
        Some(match self {
            DefaultCredential::NoAccount { reason } => SentCredential::NoAccount { reason: reason.clone() },
            DefaultCredential::Account { account, .. } => SentCredential::Account { account: account.clone() },
            DefaultCredential::Unnamed { account, reason } => SentCredential::Blocked {
                account: account.clone(),
                why: UnusableLogin::Unreadable,
                reason: reason.clone(),
            },
            DefaultCredential::Blocked { reason, account, why } => {
                SentCredential::Blocked { account: account.clone()?, why: *why, reason: reason.clone() }
            }
        })
    }
}
