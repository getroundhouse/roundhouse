use serde::{Deserialize, Serialize};

use super::super::{GithubAccountId, GithubLoginKind, GithubRepositoryName, GithubUsername, InstalledApp};

/// GitHub showed the project’s account no `repository`, as when its organization keeps out the OAuth App a sign-in is
/// through. So the hub can't say whether the branch has a pull request, and says this rather than that it has none.
/// *Unconfirmed:* the shape.
#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RepositoryUnseen {
    #[n(1)]
    pub repository: GithubRepositoryName,
    /// Two logins for the same user can have different access. Older observations lack the account ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(2)]
    pub account: Option<GithubAccountId>,
    #[n(3)]
    pub username: GithubUsername,
    #[n(4)]
    pub login: GithubLoginKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(5)]
    pub installation: Option<InstalledApp>,
    /// GitHub's own words.
    #[n(6)]
    pub said: String,
    /// Where the person grants the organization access to the OAuth App a sign-in is through. Only for a sign-in's
    /// account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[n(7)]
    pub approve_at: Option<String>,
}

impl RepositoryUnseen {
    pub fn owner(&self) -> &str {
        self.repository.owner()
    }
}
