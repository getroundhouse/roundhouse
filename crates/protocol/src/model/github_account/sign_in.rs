use serde::{Deserialize, Serialize};

use super::super::{GithubAccountId, GithubSignInId, GithubUserCode, Rev};

/// A sign-in through GitHub's device flow, which the hub runs whether or not any client is there. One approved as a
/// user the hub holds a sign-in for renews that account's login in place.
///
/// Once it has ended, its record stays until another sign-in starts. A waiting one doesn't outlive its hub, so the next
/// hub records it as ended.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubSignIn {
    pub id: GithubSignInId,
    pub status: GithubSignInStatus,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GithubSignInStatus {
    /// Waits for the person to enter `code` at `address`, such as `https://github.com/login/device`, until
    /// `code_ends_at_ms` by the hub's clock.
    Waiting { code: GithubUserCode, address: String, code_ends_at_ms: i64 },
    /// Signed in as `account`, which it made, or whose login it renewed.
    Approved { account: GithubAccountId },
    /// The person refused it on GitHub.
    Refused,
    /// Its code ended first, or the hub stopped while it waited.
    Ended,
    /// A client cancelled it.
    Cancelled,
    /// GitHub answered with something the hub can't go on from, or the hub couldn't keep what it gave.
    Failed { message: String },
    #[serde(other)]
    Unknown,
}

impl GithubSignInStatus {
    pub fn is_waiting(&self) -> bool {
        matches!(self, Self::Waiting { .. })
    }
}
