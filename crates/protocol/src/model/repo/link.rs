use serde::{Deserialize, Serialize};

use super::RepoUrl;
use crate::model::{GithubRepositoryId, GithubRepositoryName};

/// Roundhouse's decision, so it's on the record, and changes only when a person adds the checkout again. What the host
/// says of the repository is an observation asked for by the ID, so a rename leaves the link.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "host", rename_all = "snake_case")]
pub enum RepoLink {
    /// `by` is the form of address a machine left to its own git login clones it by, since it may have a login for only
    /// one.
    Github { id: GithubRepositoryId, by: AddressForm },
    /// A repository on a host with nothing behind it to ask, by its address, which is its ID. It has nothing to follow
    /// a rename by, and nothing of pull requests.
    Plain { url: RepoUrl },
    /// One a newer peer sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AddressForm {
    Https,
    /// `ssh://`, or scp's form, such as `git@github.com:ada/roundhouse.git`.
    Ssh,
    /// One a newer peer sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl AddressForm {
    /// SSH for any address but `http://`, `https://` and `git://`, as git reads them. `git://` has no login, so it's
    /// taken as HTTPS's, the form a machine can reach a public repository by with no login.
    pub fn of(url: &RepoUrl) -> Self {
        let lower = url.as_str().to_ascii_lowercase();
        if ["https://", "http://", "git://"].iter().any(|scheme| lower.starts_with(scheme)) {
            Self::Https
        } else {
            Self::Ssh
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Linking {
    Linked {
        link: RepoLink,
    },
    /// GitHub hasn't said which repository the address names, so nothing of GitHub's works for it, cloning included.
    /// Why is the observation [`Observation::RepositoryUnlinked`](crate::model::Observation::RepositoryUnlinked).
    NotLinked {
        repository: GithubRepositoryName,
    },
    /// It has no address to link by: its checkout's `origin` has none, or no worker on the hub's machine has read it.
    /// It works on the hub's machine, from its checkout.
    NoAddress,
    /// One a newer peer sent, which this build doesn't know. Also what a hub from before links reads as, since it says
    /// nothing of one.
    #[default]
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum Unlinked {
    /// No connected GitHub account's login can be used.
    NoAccount,
    /// No connected account can see it. `said` is GitHub's own words to the first account asked, which a workspace's
    /// warning gives. Empty from a hub from before it was sent.
    NotFound {
        #[serde(default)]
        said: String,
    },
    /// GitHub couldn't be asked, or didn't say, as `why` says, such as while it can't be reached.
    CouldntTell { why: String },
    /// One a newer hub sent, which this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl Linking {
    pub fn link(&self) -> Option<&RepoLink> {
        match self {
            Self::Linked { link } => Some(link),
            Self::NotLinked { .. } | Self::NoAddress | Self::Unknown => None,
        }
    }

    pub fn github(&self) -> Option<&GithubRepositoryId> {
        match self.link()? {
            RepoLink::Github { id, .. } => Some(id),
            RepoLink::Plain { .. } | RepoLink::Unknown => None,
        }
    }
}
