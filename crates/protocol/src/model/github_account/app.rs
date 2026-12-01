use serde::{Deserialize, Serialize};

use super::super::Rev;
use super::{GithubAppId, GithubInstallationId, GithubUserNumber};

/// A GitHub App the person made through GitHub's manifest flow, whose private key the hub keeps in a file, never on a
/// record. Each installation is a [`GithubAccount`](super::GithubAccount). It's made private, so it has at most one, on
/// its owner, unless it's made public on GitHub later. *Unconfirmed:* an app as a record of its own, apart from its
/// installations' accounts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubApp {
    pub id: GithubAppId,
    pub rev: Rev,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct GithubInstallation {
    pub app: GithubAppId,
    pub id: GithubInstallationId,
    /// What GitHub calls it is the observation `InstalledOn`.
    pub on: GithubUserNumber,
}
