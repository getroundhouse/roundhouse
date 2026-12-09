use github::{Github, PushAnswer};
use protocol::model::{GithubRepositoryName, GithubUsername, InstalledApp, Reach, Unlinked};

use crate::github_logins::DefaultCredential;

/// Nothing of GitHub's works for one `Unlinked` until it's linked, so the check asks GitHub nothing of it. Its `why` is
/// `None` while the hub hasn't asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PushesTo {
    Linked(GithubRepositoryName),
    Unlinked { repository: GithubRepositoryName, why: Option<Unlinked> },
    Nowhere,
}

/// GitHub's answer for a linked one, and otherwise what the default says without asking, since the hub holds no token
/// for each machine's own login. Workers send even a push to GitHub's SSH addresses through the default, so where a
/// checkout's own pushes go doesn't change it. Returns whether it's GitHub's answer to this check.
pub(super) async fn reach(github: &Github, pushes_to: PushesTo, default: &DefaultCredential) -> (Reach, bool) {
    let (repository, unlinked_for) = match pushes_to {
        PushesTo::Linked(repository) => (repository, None),
        PushesTo::Unlinked { repository, why } => (repository, Some(why)),
        PushesTo::Nowhere => return (Reach::NotOnGithub, false),
    };
    let (credential, username, installation) = match default {
        DefaultCredential::Account { credential, username, installation, .. } => {
            (credential, username.clone(), installation.clone())
        }
        DefaultCredential::NoAccount { reason } | DefaultCredential::Blocked { reason, .. } => {
            return (Reach::Blocked { repository, reason: reason.clone() }, false);
        }
        // Which the check of reach checks nothing with, since it can't name the account. Can't tell, were it asked.
        DefaultCredential::Unnamed { reason, .. } => {
            return (Reach::CouldntTell { repository, why: reason.clone() }, false);
        }
    };
    if let Some(why) = unlinked_for {
        return (unlinked(repository, username, installation, why), false);
    }
    let reach = match github.push_reach(&repository, credential).await {
        Ok(PushAnswer::Takes) => Reach::Pushes { repository, username },
        Ok(PushAnswer::Refused(reason)) => Reach::Refused { repository, username, reason, installation },
        Ok(PushAnswer::NotFound) => Reach::NotFound { repository, username, installation },
        Ok(PushAnswer::TokenRefused) => Reach::TokenRefused { repository, username, installation },
        Err(e) => Reach::CouldntTell { repository, why: e.message },
    };
    (reach, true)
}

/// Where no connected account can see it, nor can the default, which is one of them. Otherwise it can't be told
/// without asking GitHub of it.
fn unlinked(
    repository: GithubRepositoryName,
    username: GithubUsername,
    installation: Option<InstalledApp>,
    why: Option<Unlinked>,
) -> Reach {
    match why {
        Some(Unlinked::NotFound { .. }) => Reach::NotFound { repository, username, installation },
        Some(Unlinked::CouldntTell { why }) => Reach::CouldntTell { repository, why },
        Some(Unlinked::NoAccount | Unlinked::Unknown) | None => {
            let why = "the hub hasn't asked GitHub which repository it is as the default".to_owned();
            Reach::CouldntTell { repository, why }
        }
    }
}
